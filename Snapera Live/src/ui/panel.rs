//! The control panel's contents. Plain egui, no Bevy: it edits [`Settings`]
//! directly and returns [`Action`]s for things the app has to do itself.

use std::collections::HashMap;

use egui::{Align, Context, Layout, RichText, ScrollArea, Sense, Ui, Vec2};

use super::bodymap;
use snapera_shared::formats;
use super::theme::{self, Look, bold, radius, with_alpha};
use super::widgets::{
    button, card, chip, chip_sized, color_row, list_item, log_slider_row, primary_button, row, segmented, slider_row, swatch,
    toggle, vec3_row,
};
use crate::settings::{
    AvatarSettings, CameraSettings, MouthShape, OutputSettings, Palette, PixelFormat, PoseSettings, PropMode,
    PropSettings, Settings, ThemeMode, ThemeSettings, TrackingSettings, VoiceMode, VoiceSettings,
};
use crate::props::{PropGizmo, rotate_prop};
use crate::settings::{AttachTarget, OutputTo, RenderScale, Upscaler, can_attach_to_prop};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Section {
    #[default]
    /// The avatar and its pose.
    Avatar,
    Props,
    /// Finding avatars and props on websites.
    Browse,
    Tracking,
    Cutouts,
    Triggers,
    /// VR headsets and body trackers.
    Vr,
    /// The webcam, and where and how the output goes.
    Output,
    /// The look, the sign-ins, what may go online.
    Settings,
}

impl Section {
    const ALL: [(Self, &'static str); 9] = [
        (Self::Avatar, "Avatar & pose"),
        (Self::Props, "Scene"),
        (Self::Browse, "Browse"),
        (Self::Tracking, "Tracking"),
        (Self::Vr, "VR"),
        (Self::Cutouts, "Face cutouts"),
        (Self::Output, "Camera & output"),
        (Self::Triggers, "Triggers"),
        (Self::Settings, "Settings"),
    ];
}

/// A feature that uses the internet (see `OnlineSettings`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Online {
    Browse,
    Twitch,
    YouTube,
    Kick,
    Updates,
}

impl Online {
    pub fn allowed(self, online: &crate::settings::OnlineSettings) -> bool {
        match self {
            Self::Browse => online.browse,
            Self::Twitch => online.twitch,
            Self::YouTube => online.youtube,
            Self::Kick => online.kick,
            Self::Updates => online.updates,
        }
    }
}

/// The online feature an action belongs to, if it would use the internet.
pub fn goes_online(action: &Action) -> Option<Online> {
    match action {
        Action::BrowseSearch(_)
        | Action::BrowseMore
        | Action::BrowseRetry(_)
        | Action::BrowseDownload(_)
        | Action::BrowseDownloadAnyway(_)
        | Action::BrowseSignIn(_)
        | Action::BrowsePreview(_) => Some(Online::Browse),
        Action::TwitchConnect => Some(Online::Twitch),
        Action::YouTubeConnect => Some(Online::YouTube),
        Action::KickConnect => Some(Online::Kick),
        Action::CheckForUpdates => Some(Online::Updates),
        _ => None,
    }
}

/// Things the panel asks the app to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Open a file dialog and add an avatar to the library.
    AddAvatar,
    /// Open a file dialog and add a prop.
    AddProp,
    /// Add a prop from a file already in the props folder.
    AddPropFromLibrary(String),
    RefreshLibrary,
    /// Browse: search (anew), show more, download, sign in or out, open a
    /// web page, use a downloaded avatar.
    BrowseSearch(crate::browse_api::Query),
    BrowseMore,
    /// Search one site again after it went wrong.
    BrowseRetry(crate::browse_api::Site),
    BrowseDownload(Box<crate::browse_api::Item>),
    /// Open the file dialog for a background picture.
    PickBackground,
    KickConnect,
    KickDisconnect,
    AddAnimation,
    /// Play this file of the library; looped or once.
    PlayAnimation(String, bool),
    StopAnimation,
    RemoveAnimation(String),
    /// Show again the characters hidden for not having been usable.
    BrowseShowHidden,
    /// Make it into an avatar although some of its bones weren't found.
    BrowseDownloadAnyway(Box<crate::browse_api::Item>),
    BrowseSignIn(crate::browse_api::Site),
    BrowseSignOut(crate::browse_api::Site),
    BrowseOpen(String),
    /// Show this item in the preview (it was clicked).
    BrowsePreview(Box<crate::browse_api::Item>),
    /// Turn the preview (a drag: across, up).
    BrowsePreviewTurn(f32, f32),
    BrowseUseAvatar(String),
    /// Move an avatar file (path inside `assets`) to the Recycle Bin.
    RemoveAvatar(String),
    RefreshCameras,
    /// List the microphones again.
    RefreshMicrophones,
    /// Set the voice's noise gate just above the room's noise right now.
    VoiceGateFromRoom,
    Recalibrate,
    /// Start calibrating the hands or the face cutouts, or stop.
    Calibrate(crate::calibrate::Kind),
    CalibrateStop,
    OpenAssetsFolder,
    OpenLogsFolder,
    CheckForUpdates,
    /// Install (true) or uninstall (false) the virtual camera.
    InstallCamera(bool),
    OpenCameraLog,
    /// Move a prop file (path inside `assets`) to the Recycle Bin.
    RemoveProp(String),
    /// Attach a prop (by id) to something, keeping it where it is.
    AttachProp(u64, AttachTarget),
    /// Close a hand's fingers onto a prop (its id): see `grip`.
    FitFingers(u64, crate::handrig::Side),
    /// Rename an avatar (path inside `assets`) to this name.
    RenameAvatar(String, String),
    /// Rename a saved scene (path inside `assets`) to this name.
    RenameScene(String, String),
    /// Copy another avatar's scene into this avatar's scenes and load it.
    ImportScene { file: String, with_pose: bool },
    /// Sign in to Twitch (if needed) and listen to the channel.
    TwitchConnect,
    /// Stop listening (a code being waited for is dropped).
    TwitchDisconnect,
    /// Stop listening and forget the sign-in.
    TwitchForget,
    /// Set a trigger (by id) off as if its event had happened.
    /// Sign in to YouTube (if needed) and listen to the live chat.
    /// Download the Spout2 plugin for OBS and start its installer (asked
    /// for, and confirmed, in the Spout card).
    InstallObsPlugin,
    /// Pack the Stream Deck plugin and open it for the Stream Deck app.
    InstallStreamDeck,
    YouTubeConnect,
    YouTubeDisconnect,
    /// Forget the YouTube sign-in.
    YouTubeForget,
    TestTrigger(u64),
    /// Download NVIDIA's DLSS library into Snapera's folder.
    FetchDlssLibrary,
    /// Show the folder `snapera-live.exe` is in (for NVIDIA's DLSS library).
    OpenProgramFolder,
    /// Open this avatar (path inside `assets`) in Snapera Create, to edit it.
    EditInCreate(String),
    /// Open Snapera Create to make a new avatar.
    NewInCreate,
    /// Save the current scene (its props and the avatar's placement) under
    /// this name.
    SaveScene(String),
    /// Replace the current scene with a saved one (path inside `assets`).
    LoadScene(String),
    /// Open the "New scene" picker (reads the saved scenes to import from).
    OpenNewScene,
    /// Close the "New scene" picker without making a scene (handled in the
    /// panel itself).
    CloseNewScene,
    /// Start a new scene with these things in it. The avatar goes to the
    /// imported placement, or back to the middle.
    NewScene(NewScene),
    /// Move a saved scene file to the Recycle Bin.
    RemoveScene(String),
}

/// What the panel shows about the virtual camera.
#[derive(Clone, Debug, Default)]
pub struct VcamView {
    pub supported: bool,
    pub installed: bool,
    pub running: bool,
    pub in_use: bool,
    pub busy: bool,
    pub message: String,
    /// What went wrong installing, kept until the next try.
    pub problem: Option<String>,
}

/// "0.1.0" is shown as "v0.1"; "0.1.2" as "v0.1.2".
pub fn short_version(version: &str) -> String {
    let v = version.strip_suffix(".0").unwrap_or(version);
    format!("v{v}")
}

/// One file in the avatar or prop library.
#[derive(Clone, Debug, PartialEq)]
pub struct LibraryEntry {
    /// Path inside `assets`, with forward slashes.
    pub file: String,
    pub name: String,
    pub size_kb: u64,
}

/// Live information the panel shows but doesn't edit.
#[derive(Default)]
pub struct PanelInfo<'a> {
    pub cameras: &'a [String],
    /// Position in `cameras` of the camera in use.
    pub camera_selected: Option<usize>,
    pub camera_status: &'a str,
    pub camera_fps: f32,
    pub tracking: bool,
    pub tracking_fps: f32,
    pub tracking_ms: f32,
    pub output_fps: f32,
    /// Time per app frame, in milliseconds.
    pub frame_ms: f32,
    pub avatars: &'a [LibraryEntry],
    /// What happened to the last avatar added (good, what).
    pub library_notice: Option<&'a (bool, String)>,
    /// Browse's preview: its state, and its picture (texture, size).
    pub browse_preview: Option<(crate::browse_preview::PreviewState, egui::TextureId)>,
    pub prop_files: &'a [LibraryEntry],
    /// Saved scenes.
    pub scene_files: &'a [LibraryEntry],
    /// Scenes of other avatars (and from before scenes were per avatar).
    pub import_scenes: &'a [ImportScene],
    /// The scene's props differ from when it was last saved or loaded.
    pub scene_dirty: bool,
    /// Humanoid bones of the current avatar, such as "Head".
    pub bones: &'a [String],
    pub preview: Option<(egui::TextureId, Vec2)>,
    /// The rendered output image and its size in pixels.
    pub output: Option<(egui::TextureId, Vec2)>,
    /// How open the tracker sees the mouth and how closed the eyes (0 to 1).
    pub mouth_level: f32,
    pub blink_level: f32,
    /// Brows (-1 to 1), smile (0 to 1) and gaze (across, down: -1 to 1), as
    /// tracked; and what the avatar can show of them (brows, smile, eyes).
    pub face_levels: (f32, f32, (f32, f32)),
    /// Every face shape the avatar in use has, and its file (the key its
    /// choices are kept under).
    pub face_shapes: &'a [crate::faceshapes::ShapeInfo],
    pub face_file: &'a str,
    /// Why other programs can't set triggers off, if switched on and not
    /// working.
    pub control_problem: Option<&'a str>,
    /// What went wrong with the background picture, if anything.
    pub background_problem: Option<&'a str>,
    pub face_shows: [bool; 3],
    pub mic: MicView<'a>,
    /// Which of your hands the tracker sees right now: left, right.
    pub hands_seen: [bool; 2],
    /// How the output is being upscaled, for the Performance card.
    pub upscale: crate::upscale::UpscaleInfo,
    /// What Browse has found and where its sign-ins and downloads stand.
    pub browse: crate::browse::View,
    /// While the avatar is loading.
    pub avatar_loading: bool,
    /// Why the avatar's file couldn't be read, if it couldn't.
    pub avatar_failed: Option<String>,
    /// While a scene is coming in: props still loading, of how many.
    pub props_loading: Option<(usize, usize)>,
    /// A calibration under way: which, what to do, how far along (0 to 1).
    pub calibrating: Option<(crate::calibrate::Kind, &'static str, f32)>,
    /// What came of the last one, and for which.
    pub calibrated: Option<(crate::calibrate::Kind, String)>,
    /// Where the Twitch connection stands.
    pub twitch: crate::twitch::Status,
    /// Where the YouTube connection stands, and the units of Google's daily
    /// allowance spent since Snapera started.
    pub youtube: crate::youtube::Status,
    pub kick: crate::kick::Status,
    /// The library's animations (file, name), the one playing with how
    /// far through it is, and what went wrong with the last.
    pub clips: &'a [(String, String)],
    pub clip_playing: Option<(&'a str, f32)>,
    pub clip_problem: Option<&'a str>,
    /// What the VMC and phone listeners say of themselves.
    pub remote_notes: (&'a str, &'a str, &'a str),
    /// Where the Spout sender stands.
    pub spout: crate::spout::SpoutStatus,
    /// Why Spout copies frames off the graphics card though the renderer
    /// could share them without.
    pub spout_copy_reason: Option<String>,
    /// The Spout2 plugin for OBS: whether it's installed, and where
    /// installing it from Snapera stands.
    pub obs_plugin: (bool, crate::obs_plugin::Install),
    /// The Stream Deck app and the Snapera plugin: what's on this PC, and
    /// where installing the plugin stands.
    pub stream_deck: (crate::streamdeck::Found, crate::streamdeck::Install),
    /// How the last "Fit fingers" went: the prop, the hand, and what to say.
    pub grip_result: Option<(u64, crate::handrig::Side, String)>,
    /// The output suggested for this PC, and why (none: still looking).
    pub output_advice: Option<(OutputTo, String)>,
    pub youtube_units: u64,
    /// What happened on stream lately and what it set off, newest first.
    pub trigger_log: &'a [String],
    /// Where downloading NVIDIA's DLSS library stands.
    pub dlss_fetch: crate::dlss::Fetch,
    /// Live cutout textures (avatar's left eye, right eye, mouth) and sizes.
    pub cutout_previews: Option<[(egui::TextureId, Vec2); 3]>,
    /// Whether the avatar's face was found, for automatic placement.
    pub cutout_status: &'a str,
    pub vcam: VcamView,
    /// App version, such as "0.1.0".
    pub version: &'a str,
    /// The prop under the mouse in the output preview.
    pub prop_hover: Option<PropHoverView>,
    /// The selected prop's handles in the output preview.
    pub gizmo: PropGizmo,
    /// Snapera Create is running (it takes "Edit in Create" requests itself).
    pub create_running: bool,
    /// Snapera's icon, for the header.
    pub logo: Option<egui::TextureId>,
}

/// The microphone, for the voice lip sync card.
#[derive(Clone, Copy, Debug, Default)]
pub struct MicView<'a> {
    pub devices: &'a [String],
    pub status: &'a str,
    pub listening: bool,
    /// Loudness right now, in decibels (-80 to 0).
    pub db: f32,
    /// Mouth opening from the voice, 0 to 1.
    pub level: f32,
    /// How much it sounds like A, I, U, E, O.
    pub vowels: [f32; 5],
    /// Which of those mouth shapes the avatar has.
    pub vowel_shapes: [bool; 5],
}

/// A prop under the mouse in the output preview, and how its position
/// setting moves with the mouse.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PropHoverView {
    pub id: u64,
    /// Change of the position setting per meter right / up on screen.
    pub right: [f32; 3],
    pub up: [f32; 3],
    /// Distance from the output camera, in meters.
    pub depth: f32,
}

/// What a drag in the output preview is moving.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dragging {
    Avatar,
    Prop(PropHoverView),
    /// A prop (id) along one axis of its position, by its arrow.
    Axis(u64, usize),
    /// A prop (id) around one axis, by its circle.
    Ring(u64, usize),
}

/// A scene that can be imported for this avatar.
#[derive(Clone, Debug, PartialEq)]
pub struct ImportScene {
    /// Path inside `assets`.
    pub file: String,
    pub name: String,
    /// The avatar it belongs to (empty: saved before scenes were per avatar).
    pub avatar: String,
}

/// What a new scene starts with.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct NewScene {
    /// Where the avatar stands (none: centered, normal size, facing you).
    pub avatar: Option<crate::settings::AvatarPlacement>,
    /// Props to bring along (their ids are renumbered), each with where it
    /// is, what it's on, and whether it shows.
    pub props: Vec<PropSettings>,
    /// The pose to take (none: the pose stays as it is).
    pub pose: Option<PoseSettings>,
    /// The body parts to hide (none: all show).
    pub hidden_limbs: Option<Vec<String>>,
}

impl NewScene {
    /// Nothing was brought along.
    pub fn is_empty(&self) -> bool {
        self.props.is_empty() && self.avatar.is_none() && self.pose.is_none() && self.hidden_limbs.is_none()
    }
}

/// A scene things can be imported from, in the "New scene" picker.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneSource {
    pub name: String,
    /// Where the avatar stands in it (none in scenes saved before 0.8).
    pub avatar: Option<crate::settings::AvatarPlacement>,
    pub take_avatar: bool,
    pub props: Vec<PropSettings>,
    /// Which props to bring, one per prop.
    pub take: Vec<bool>,
    /// Its pose (none in scenes saved before 0.13).
    pub pose: Option<PoseSettings>,
    pub take_pose: bool,
    /// The body parts hidden in it.
    pub hidden_limbs: Vec<String>,
    pub take_hidden: bool,
    /// Its checkboxes are showing.
    pub open: bool,
}

impl SceneSource {
    pub fn new(name: String, avatar: Option<crate::settings::AvatarPlacement>, props: Vec<PropSettings>) -> Self {
        let take = vec![false; props.len()];
        Self {
            name,
            avatar,
            take_avatar: false,
            props,
            take,
            pose: None,
            take_pose: false,
            hidden_limbs: Vec::new(),
            take_hidden: false,
            open: false,
        }
    }

    /// With the scene's pose and hidden body parts.
    pub fn with(mut self, pose: Option<PoseSettings>, hidden_limbs: Vec<String>) -> Self {
        self.pose = pose;
        self.hidden_limbs = hidden_limbs;
        self
    }

    /// Ticks (or unticks) everything the scene has.
    pub fn take_all(&mut self, on: bool) {
        self.take.iter_mut().for_each(|t| *t = on);
        self.take_avatar = on && self.avatar.is_some();
        self.take_pose = on && self.pose.is_some();
        self.take_hidden = on && !self.hidden_limbs.is_empty();
    }

    /// How many things are ticked.
    fn ticked(&self) -> usize {
        self.take.iter().filter(|t| **t).count()
            + usize::from(self.take_avatar)
            + usize::from(self.take_pose)
            + usize::from(self.take_hidden)
    }
}

/// The open "New scene" picker.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct NewSceneDraft {
    pub sources: Vec<SceneSource>,
}

impl NewSceneDraft {
    /// The new scene, from what's ticked.
    pub fn picked(&self) -> NewScene {
        let avatar = self.sources.iter().find(|s| s.take_avatar).and_then(|s| s.avatar);
        let mut props = Vec::new();
        for s in &self.sources {
            let first = props.len();
            // Old id to new id, for props that sit on another prop.
            let mut ids = HashMap::new();
            for (p, take) in s.props.iter().zip(&s.take) {
                if *take {
                    let mut p = p.clone();
                    ids.insert(p.id, props.len() as u64 + 1);
                    p.id = props.len() as u64 + 1;
                    props.push(p);
                }
            }
            for p in &mut props[first..] {
                if p.mode == PropMode::OnProp {
                    match ids.get(&p.on_prop) {
                        Some(id) => p.on_prop = *id,
                        // What it sat on wasn't taken along.
                        None => p.attach(&AttachTarget::Scene),
                    }
                }
            }
        }
        NewScene {
            avatar,
            props,
            pose: self.sources.iter().find(|s| s.take_pose).and_then(|s| s.pose.clone()),
            hidden_limbs: self.sources.iter().find(|s| s.take_hidden).map(|s| s.hidden_limbs.clone()),
        }
    }
}

/// What the panel remembers between frames.
#[derive(Default)]
pub struct PanelState {
    pub section: Section,
    /// The setup's page, while it's shown (first launch, or run again).
    pub wizard: Option<super::wizard::Page>,
    /// (A test's `SNAPERA_WIZARD` page has been set.)
    pub wizard_test_done: bool,
    /// Animations play on and on.
    pub loop_clips: bool,
    /// (Frames a test's `SNAPERA_SCROLL` has been held.)
    pub dev_scroll_frames: u32,
    /// The face-shape editor of the Avatar section.
    pub face_editor: super::faceshapes::FaceEditorUi,
    /// The newer version whose notice was put away ("Later"), this run.
    pub update_hidden: Option<String>,
    pub browse: super::browse::BrowseUi,
    /// Avatar file waiting for "Remove" to be confirmed.
    pub confirm_remove: Option<String>,
    /// Interface scale while its slider is being dragged.
    pub pending_scale: Option<f32>,
    /// Bone edits also go to the other side, mirrored.
    pub mirror_edits: bool,
    /// Show only the output, filling the window (for OBS).
    pub clean: bool,
    pub selected_prop: Option<u64>,
    pub selected_bone: String,
    /// The "Snapera Camera isn't installed" reminder was closed this session.
    pub camera_reminder_closed: bool,
    /// The trigger (id) being edited.
    pub selected_trigger: Option<u64>,
    /// The "download and install the OBS plugin?" question is showing.
    pub confirm_obs_plugin: bool,
    /// The "Setting up DLSS" prompt is open.
    pub dlss_help: bool,
    /// Prop file waiting for "Remove" to be confirmed.
    pub confirm_remove_prop: Option<String>,
    pub confirm_remove_clip: Option<String>,
    /// Where the mouse is over the output preview (0 to 1), to find the prop
    /// under it.
    pub hover_request: Option<[f32; 2]>,
    pub dragging: Option<Dragging>,
    /// Name typed for saving the scene.
    pub scene_name: String,
    /// A scene action waiting to be confirmed.
    pub confirm_scene: Option<Action>,
    /// The "New scene" picker, while it's open.
    pub new_scene: Option<NewSceneDraft>,
    /// The prop (id) being attached by picking a spot in the preview.
    pub attaching: Option<u64>,
    /// What was picked for it there, until it's passed on.
    pub attach_picked: Option<(u64, AttachTarget)>,
    /// An avatar being renamed: its file and the name typed so far.
    pub rename_avatar: Option<(String, String)>,
    /// A saved scene being renamed: its file and the name typed so far.
    pub rename_scene: Option<(String, String)>,
    /// The "Import" list, while it's open: whether poses come along.
    pub import_scene: Option<bool>,
    /// What last went wrong (or right) with scenes.
    pub scene_message: Option<String>,
    /// What happened with Snapera Create (an avatar it sent, or why it
    /// couldn't be opened).
    pub link_message: Option<String>,
    hex: HashMap<&'static str, String>,
}

impl PanelState {
    fn hex(&mut self, key: &'static str) -> &mut String {
        self.hex.entry(key).or_default()
    }
}

const RESOLUTIONS: [(u32, u32, &str); 5] = [
    (640, 360, "640 × 360"),
    (640, 480, "640 × 480"),
    (1280, 720, "1280 × 720 (HD)"),
    (1920, 1080, "1920 × 1080 (Full HD)"),
    (3840, 2160, "3840 × 2160 (4K)"),
];

const OUTPUT_SIZES: [(u32, u32, &str); 7] = [
    (854, 480, "854 × 480"),
    (1280, 720, "1280 × 720"),
    (1920, 1080, "1920 × 1080"),
    (2560, 1440, "2560 × 1440"),
    (720, 1280, "720 × 1280 (vertical)"),
    (1080, 1920, "1080 × 1920 (vertical)"),
    (1080, 1080, "1080 × 1080 (square)"),
];

const KEY_COLORS: [([u8; 3], &str); 5] = [
    ([0, 255, 0], "Green screen"),
    ([0, 71, 187], "Blue screen"),
    ([255, 0, 255], "Magenta"),
    ([0, 0, 0], "Black"),
    ([255, 255, 255], "White"),
];

pub(super) const ACCENTS: [([u8; 3], &str); 7] = [
    (ThemeSettings::ACCENT, "Ember"),
    ([255, 77, 109], "Rose"),
    ([182, 140, 255], "Iris"),
    ([77, 163, 255], "Sky"),
    ([46, 212, 176], "Mint"),
    ([212, 255, 77], "Volt"),
    ([255, 200, 87], "Amber"),
];

/// Draws the whole panel for one frame.
/// A zip that was added had several characters in it: asks which.
fn choose_character(ctx: &Context, l: &Look) {
    let Some((from, models)) = crate::library::choosing() else { return };
    let mut chosen: Option<Vec<usize>> = None;
    let modal = egui::Modal::new(egui::Id::new("choose_character_modal")).show(ctx, |ui| {
        ui.set_width(l.text_size * 26.0);
        ui.label(RichText::new("Which character?").color(l.text).strong());
        ui.add_space(6.0);
        ui.add(egui::Label::new(RichText::new(format!("{from} has {} characters or versions in it. Pick the one to add, or add them all.", models.len())).color(l.text_dim)).wrap());
        ui.add_space(8.0);
        egui::ScrollArea::vertical().max_height(l.text_size * 22.0).show(ui, |ui| {
            for (i, (name, bytes)) in models.iter().enumerate() {
                ui.horizontal(|ui| {
                    if primary_button(ui, l, "Add").clicked() {
                        chosen = Some(vec![i]);
                    }
                    ui.label(RichText::new(name).color(l.text));
                    ui.label(RichText::new(format!("{:.1} MB", *bytes as f64 / 1_048_576.0)).color(l.text_faint).small());
                });
            }
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if button(ui, l, "Add all").clicked() {
                chosen = Some((0..models.len()).collect());
            }
            if button(ui, l, "Cancel").clicked() {
                chosen = Some(Vec::new());
            }
        });
    });
    if chosen.is_none() && modal.should_close() {
        chosen = Some(Vec::new());
    }
    if let Some(chosen) = chosen {
        crate::library::choose(chosen);
    }
}

pub fn draw(
    ctx: &Context,
    settings: &mut Settings,
    state: &mut PanelState,
    info: &PanelInfo,
) -> Vec<Action> {
    let mut actions = Vec::new();
    handle_zoom_keys(ctx, &mut settings.theme);
    theme::apply(ctx, &settings.theme);
    let l = theme::look(&settings.theme);

    if state.clean {
        clean_output(ctx, &l, settings, state, info);
        return actions;
    }
    theme::paint_backdrop(ctx, &settings.theme);
    choose_character(ctx, &l);
    if super::wizard::show(ctx, &l, settings, state, info, &mut actions) {
        return actions;
    }

    egui::TopBottomPanel::top("top")
        .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(18, 12)))
        .show_separator_line(false)
        .show(ctx, |ui| top_bar(ui, &l, settings, state, info));

    if settings.online.updates
        && let crate::updates::State::Newer(version, page) = crate::updates::state()
        && state.update_hidden.as_deref() != Some(version.as_str())
    {
        egui::TopBottomPanel::top("update")
            .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(18, 0)))
            .show_separator_line(false)
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(with_alpha(l.accent, 0.12))
                    .stroke(egui::Stroke::new(1.0_f32, with_alpha(l.accent, 0.5)))
                    .corner_radius(radius(l.control_radius))
                    .inner_margin(egui::Margin::same(8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("Snapera Live {version} is out (you have {}).", info.version)).color(l.text));
                            if primary_button(ui, &l, "Get it").clicked() {
                                actions.push(Action::BrowseOpen(page.clone()));
                            }
                            if button(ui, &l, "Later").clicked() {
                                state.update_hidden = Some(version.clone());
                            }
                        });
                    });
                ui.add_space(8.0);
            });
    }

    if let Some(note) = crate::vcam::run_from_zip() {
        egui::TopBottomPanel::top("run-from-zip")
            .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(18, 0)))
            .show_separator_line(false)
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(with_alpha(l.warn, 0.14))
                    .stroke(egui::Stroke::new(1.0_f32, with_alpha(l.warn, 0.6)))
                    .corner_radius(radius(l.control_radius))
                    .inner_margin(egui::Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(egui::Label::new(RichText::new(note).color(l.warn)).wrap());
                    });
                ui.add_space(8.0);
            });
    }

    egui::SidePanel::left("nav")
        .exact_width((l.text_size * 12.8).round())
        .resizable(false)
        .show_separator_line(false)
        .frame(egui::Frame::NONE.inner_margin(egui::Margin {
            left: 14,
            right: 4,
            top: 4,
            bottom: 14,
        }))
        .show(ctx, |ui| nav(ui, &l, settings, state));

    // Settings column: a saved share of the window, drawn at exactly that
    // width every frame (so it comes back as you left it). Its right edge is
    // dragged with the handle below.
    let width = ctx.content_rect().width();
    // Narrower than this and the cards' rows of buttons don't fit.
    let min_w = (l.text_size * 38.0).round();
    let max_w = (width * 0.65).max(min_w + 20.0);
    let wanted = (width * settings.theme.panel_fraction).clamp(min_w, max_w);
    let column = egui::SidePanel::left("settings")
        .resizable(false)
        .exact_width(wanted)
        .show_separator_line(false)
        .frame(egui::Frame::NONE.inner_margin(egui::Margin {
            left: 6,
            right: 10,
            top: 4,
            bottom: 0,
        }))
        .show(ctx, |ui| {
            // (Each section scrolls on its own: coming back to one, Browse's
            // long list above all, it's where it was left.)
            let mut area = ScrollArea::vertical().id_salt(("section", state.section as u8)).auto_shrink([false; 2]);
            // (A test's `SNAPERA_SCROLL`: held for the first frames, while
            // the section finds its height.)
            if state.dev_scroll_frames < 90
                && let Some(y) = crate::devshot::start_scroll()
            {
                state.dev_scroll_frames += 1;
                area = area.vertical_scroll_offset(y);
            }
            area.show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    match state.section {
                        Section::Avatar => {
                            avatar_section(ui, &l, &mut settings.avatar, state, info, &mut actions);
                            ui.add_space(10.0);
                            super::faceshapes::face_shapes_card(ui, &l, settings, state, info);
                            ui.add_space(10.0);
                            animations_card(ui, &l, state, info, &mut actions);
                            ui.add_space(10.0);
                            section_title(ui, &l, "Pose");
                            pose_section(ui, &l, &mut settings.pose, state, info);
                        }
                        Section::Props => {
                            props_section(ui, &l, settings, state, info, &mut actions);
                            ui.add_space(10.0);
                            scene_look_cards(ui, &l, &mut settings.output, &mut settings.background_image, &mut settings.scene.camera_locked, state, info, &mut actions);
                        }
                        Section::Tracking => {
                            tracking_section(
                                ui,
                                &l,
                                &mut settings.tracking,
                                &mut settings.voice,
                                &mut settings.cutouts,
                                info,
                                &mut actions,
                            );
                            ui.add_space(10.0);
                            section_title(ui, &l, "Other trackers");
                            iphone_card(ui, &l, &mut settings.remote, info);
                        }
                        Section::Vr => vr_cards(ui, &l, &mut settings.remote, info),
                        Section::Cutouts => cutouts_section(ui, &l, settings, info, &mut actions),
                        Section::Output => {
                            camera_section(ui, &l, &mut settings.camera, info, &mut actions);
                            ui.add_space(10.0);
                            section_title(ui, &l, "Output");
                            output_section(
                                ui,
                                &l,
                                &mut settings.output,
                                &mut settings.tracking,
                                state,
                                info,
                                &mut actions,
                            );
                        }
                        Section::Browse if !settings.online.browse => {
                            switched_off(ui, &l, "Browse", state);
                        }
                        // (Twitch, YouTube and Kick together.)
                        Section::Triggers => {
                            triggers_section(ui, &l, settings, state, info, &mut actions, Platform::All);
                        }
                        Section::Settings => {
                            settings_section(ui, &l, settings, state, info, &mut actions);
                        }
                        Section::Browse => super::browse::browse_section(ui, &l, &mut state.browse, &mut settings.browse, info, &mut actions),
                    }
                    ui.add_space(14.0);
                });
        });
    column_handle(ctx, column.response.rect, width, min_w, max_w, &mut settings.theme);

    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.inner_margin(egui::Margin {
            left: 8,
            right: 18,
            top: 4,
            bottom: 18,
        }))
        .show(ctx, |ui| {
            // Browsing: what's clicked shows here, not the output.
            if state.section == Section::Browse {
                super::browse::preview_card(ui, &l, &mut state.browse, info, &mut actions);
            } else {
                output_card(ui, &l, settings, state, info);
            }
        });
    camera_reminder(ctx, &l, settings, state, info);
    dlss_help(ctx, &l, state, info, &mut actions);
    actions
}

/// A small floating note over the preview when Snapera Camera isn't
/// installed, with a shortcut to its settings. Close it with × (until next
/// start) or "Don't remind me" (for good).
fn camera_reminder(
    ctx: &Context,
    l: &Look,
    settings: &mut Settings,
    state: &mut PanelState,
    info: &PanelInfo,
) {
    let v = &info.vcam;
    let show = v.supported
        && !v.installed
        && !v.busy
        && settings.output.remind_camera_install
        && !state.camera_reminder_closed
        && state.section != Section::Output;
    if !show {
        return;
    }
    egui::Area::new(egui::Id::new("camera_reminder"))
        .anchor(egui::Align2::RIGHT_TOP, Vec2::new(-34.0, 104.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            theme::card(l).show(ui, |ui| {
                ui.set_max_width(l.text_size * 22.0);
                ui.horizontal(|ui| {
                    let (dot, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                    ui.painter().circle_filled(dot.center(), 4.5, l.accent);
                    ui.label(
                        RichText::new("Snapera Camera isn't installed")
                            .font(bold(l.text_size))
                            .color(l.text),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(egui::Button::new(RichText::new("×").size(l.text_size * 1.3).color(l.text_faint)).frame(false))
                            .on_hover_text("Hide until next start")
                            .clicked()
                        {
                            state.camera_reminder_closed = true;
                        }
                    });
                });
                ui.label(
                    RichText::new(
                        "Install it once so Discord, Zoom, Teams and browsers can use your avatar as a webcam.",
                    )
                    .color(l.text_faint)
                    .small(),
                );
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if primary_button(ui, l, "Click here to set it up").clicked() {
                        state.section = Section::Output;
                    }
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Don't remind me").color(l.text_faint).small(),
                            )
                            .frame(false),
                        )
                        .clicked()
                    {
                        settings.output.remind_camera_install = false;
                    }
                });
            });
        });
}

// ---------------------------------------------------------------------------
// Triggers
// ---------------------------------------------------------------------------

use crate::triggers::{Then, Trigger, When, Who};
use crate::triggers::Platform;
use crate::twitch::Status as TwitchStatus;
use crate::youtube::Status as YouTubeStatus;

/// A trigger's event, in a few words.
fn when_words(when: &When) -> String {
    match when {
        When::ChatCommand { command, who } => {
            let who = match who {
                Who::Everyone => "",
                Who::Subscribers => " from a subscriber",
                Who::Moderators => " from a moderator",
                Who::Broadcaster => " from you",
            };
            format!("\"{}\" in chat{who}", command.trim())
        }
        When::Redeem { reward } => format!("\"{}\" redeemed", reward.trim()),
        When::Follow => "a follow".to_owned(),
        When::Subscribe => "a sub".to_owned(),
        When::GiftSubs { at_least } => format!("{at_least}+ gifted subs"),
        When::Raid { at_least } => format!("a raid of {at_least}+"),
        When::Bits { at_least } => format!("{at_least}+ bits"),
        When::YouTubeCommand { command, who } => {
            let who = match who {
                Who::Everyone => "",
                Who::Subscribers => " from a member",
                Who::Moderators => " from a moderator",
                Who::Broadcaster => " from you",
            };
            format!("\"{}\" in chat{who}", command.trim())
        }
        When::SuperChat { at_least } => format!("a Super Chat of {at_least:.0}+"),
        When::Member => "a new member".to_owned(),
        When::GiftMembers { at_least } => format!("{at_least}+ gifted memberships"),
        When::AnyCommand { command, .. } => format!("\"{}\" in any chat", command.trim()),
        When::KickCommand { command, .. } => format!("\"{}\" in Kick chat", command.trim()),
        When::KickFollow => "a Kick follow".to_owned(),
        When::KickSub => "a Kick sub".to_owned(),
        When::KickGift { at_least } => format!("{at_least}+ gifted Kick subs"),
        When::AnySub => "a new sub or member".to_owned(),
        When::AnyGift { at_least } => format!("{at_least}+ gifted subs or memberships"),
        When::Shortcut { key } => match crate::shortcuts::key_name(key) {
            Some(name) => name,
            None if key.trim().is_empty() => "from outside".to_owned(),
            None => format!("\"{}\" (not a key)", key.trim()),
        },
    }
}

/// What a trigger does, in a few words.
fn then_words(then: &Then) -> String {
    match then {
        Then::Scene { file } if file.is_empty() => "load a scene (none picked)".to_owned(),
        Then::Scene { file } => format!("load scene {}", crate::library::scene_name(file)),
        Then::Pose { file } if file.is_empty() => "take a pose (none picked)".to_owned(),
        Then::Pose { file } => format!("take the pose of {}", crate::library::scene_name(file)),
        Then::Prop { name, show } if name.is_empty() => {
            format!("{} a prop (none picked)", if *show { "show" } else { "hide" })
        }
        Then::Prop { name, show } => format!("{} {name}", if *show { "show" } else { "hide" }),
        Then::Animation { file } if file.is_empty() => "play an animation (none picked)".to_owned(),
        Then::Animation { file } => format!("play {}", file.rsplit('/').next().unwrap_or(file)),
        Then::Part { name, .. } if name.is_empty() => "turn a switch of the avatar (none picked)".to_owned(),
        Then::Part { name, piece, on } => format!("{} {}", match (*piece, *on) { (true, true) => "show", (true, false) => "hide", (false, true) => "turn on", (false, false) => "turn off" }, crate::translate::shown(name)),
        Then::Avatar { file, .. } if file.is_empty() => "switch avatar (none picked)".to_owned(),
        Then::Avatar { file, animation } if animation.is_empty() => format!("switch to {}", crate::settings::avatar_key(file)),
        Then::Avatar { file, animation } => format!("switch to {} and play {}", crate::settings::avatar_key(file), animation.rsplit('/').next().unwrap_or(animation)),
    }
}

/// What "Sign out" does, for the Twitch card.
const TWITCH_SIGN_OUT: &str = "Snapera forgets this channel. To use another account, sign out, then sign in again: \
                               Twitch approves whichever account your browser is signed in to there";

fn twitch_card(ui: &mut Ui, l: &Look, settings: &mut Settings, info: &PanelInfo, actions: &mut Vec<Action>) {
    let status = &info.twitch;
    let t = &mut settings.twitch;
    card(
        ui,
        l,
        "Twitch: your channel",
        |ui| {
            let (dot, text) = match status {
                TwitchStatus::Off => (l.text_faint, "Not connected".to_owned()),
                TwitchStatus::Starting => (l.accent, "Connecting…".to_owned()),
                TwitchStatus::Code { .. } => (l.accent, "Waiting for the code".to_owned()),
                TwitchStatus::Connected { login, .. } => (l.good, format!("Listening to {login}")),
                TwitchStatus::Reconnecting => (l.warn, "Connecting again…".to_owned()),
                TwitchStatus::Failed(_) => (l.warn, "Not connected".to_owned()),
            };
            chip(ui, l, dot, &text);
        },
        |ui| {
            match status {
                TwitchStatus::Code { code, url } => {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("One more step: approve Snapera at Twitch, signed in as your channel. Snapera isn't connected until you do.")
                            .color(l.accent)
                            .small(),
                    );
                    if primary_button(ui, l, "Open Twitch to approve").clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                    }
                    ui.label(RichText::new("If Twitch asks for a code, it's this one:").color(l.text_dim).small());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(code).font(bold(l.text_size * 1.8)).color(l.text));
                        if button(ui, l, "Copy").clicked() {
                            ui.ctx().copy_text(code.clone());
                        }
                    });
                    ui.label(
                        RichText::new("Snapera only asks to read: chat, channel points, follows, subs and bits.")
                            .color(l.text_faint)
                            .small(),
                    );
                    if button(ui, l, "Cancel").clicked() {
                        actions.push(Action::TwitchDisconnect);
                    }
                }
                TwitchStatus::Connected { missing, .. } => {
                    if !missing.is_empty() {
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!(
                                    "Twitch doesn't offer this channel: {}. (Channel points, subs and bits \
                                     come with being an affiliate or partner.)",
                                    missing.join(", ")
                                ))
                                .color(l.text_faint)
                                .small(),
                            )
                            .wrap(),
                        );
                    }
                    ui.horizontal(|ui| {
                        if button(ui, l, "Disconnect").clicked() {
                            actions.push(Action::TwitchDisconnect);
                        }
                        if button(ui, l, "Sign out").on_hover_text(TWITCH_SIGN_OUT).clicked() {
                            actions.push(Action::TwitchForget);
                        }
                    });
                }
                TwitchStatus::Starting | TwitchStatus::Reconnecting => {
                    if button(ui, l, "Cancel").clicked() {
                        actions.push(Action::TwitchDisconnect);
                    }
                }
                TwitchStatus::Off | TwitchStatus::Failed(_) => {
                    if let TwitchStatus::Failed(why) = status {
                        ui.add(egui::Label::new(RichText::new(why).color(l.warn).small()).wrap());
                    }
                    if t.refresh_token.is_empty() {
                        ui.add(
                            egui::Label::new(
                                RichText::new(
                                    "Sign in with your own Twitch account: Snapera shows a code, you type it at \
                                     Twitch, and Snapera listens to your channel. It only asks to read (chat, \
                                     channel points, follows, subs, bits).",
                                )
                                .color(l.text_faint)
                                .small(),
                            )
                            .wrap(),
                        );
                    }
                    ui.horizontal(|ui| {
                        let label = if t.refresh_token.is_empty() { "Sign in to Twitch" } else { "Connect" };
                        if primary_button(ui, l, label).clicked() {
                            actions.push(Action::TwitchConnect);
                        }
                        if !t.refresh_token.is_empty() && button(ui, l, "Sign out").on_hover_text(TWITCH_SIGN_OUT).clicked() {
                            actions.push(Action::TwitchForget);
                        }
                    });
                }
            }
            row(ui, l, "At start", |ui| {
                toggle(ui, l, &mut t.connect_at_start);
                ui.label(
                    RichText::new("Connect when Snapera starts, once signed in")
                        .color(l.text_faint)
                        .small(),
                );
            });
        },
    );
}

fn youtube_card(ui: &mut Ui, l: &Look, settings: &mut Settings, info: &PanelInfo, actions: &mut Vec<Action>) {
    let status = &info.youtube;
    let y = &mut settings.youtube;
    let note = |ui: &mut Ui, text: &str, color: egui::Color32| {
        ui.add(egui::Label::new(RichText::new(text).color(color).small()).wrap());
    };
    card(
        ui,
        l,
        "YouTube: your channel",
        |ui| {
            let (dot, text) = match status {
                YouTubeStatus::Off | YouTubeStatus::Failed(_) => (l.text_faint, "Not connected".to_owned()),
                YouTubeStatus::Starting => (l.accent, "Connecting…".to_owned()),
                YouTubeStatus::Code { .. } => (l.accent, "Waiting for the code".to_owned()),
                YouTubeStatus::Waiting { channel } => (l.warn, format!("{channel}: no live chat yet")),
                YouTubeStatus::Connected { channel } => (l.good, format!("Listening to {channel}")),
                YouTubeStatus::Reconnecting => (l.warn, "Connecting again…".to_owned()),
            };
            chip(ui, l, dot, &text);
        },
        |ui| {
            match status {
                YouTubeStatus::Code { code, url } => {
                    ui.add_space(4.0);
                    note(
                        ui,
                        "One more step: open Google's page, type this code, and pick the Google account of your \
                         channel. Snapera isn't connected until you do.",
                        l.accent,
                    );
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(code).font(bold(l.text_size * 1.8)).color(l.text));
                        if button(ui, l, "Copy").clicked() {
                            ui.ctx().copy_text(code.clone());
                        }
                    });
                    if primary_button(ui, l, "Copy the code and open Google").clicked() {
                        ui.ctx().copy_text(code.clone());
                        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                    }
                    note(
                        ui,
                        "Snapera only asks to read (\"View your YouTube account\"). If Google says the app isn't \
                         verified, that's because Snapera's YouTube sign-in is still in Google's testing stage: \
                         your Google account has to be on its list of testers.",
                        l.text_faint,
                    );
                    if button(ui, l, "Cancel").clicked() {
                        actions.push(Action::YouTubeDisconnect);
                    }
                }
                YouTubeStatus::Waiting { .. } => {
                    note(
                        ui,
                        "Signed in. Snapera connects to the chat by itself once the channel is live (it looks \
                         every minute and a half). It doesn't listen before that, to save Google's allowance.",
                        l.text_faint,
                    );
                    if button(ui, l, "Disconnect").clicked() {
                        actions.push(Action::YouTubeDisconnect);
                    }
                }
                YouTubeStatus::Connected { .. } => {
                    if button(ui, l, "Disconnect").clicked() {
                        actions.push(Action::YouTubeDisconnect);
                    }
                }
                YouTubeStatus::Starting | YouTubeStatus::Reconnecting => {
                    if button(ui, l, "Cancel").clicked() {
                        actions.push(Action::YouTubeDisconnect);
                    }
                }
                YouTubeStatus::Off | YouTubeStatus::Failed(_) => {
                    if let YouTubeStatus::Failed(why) = status {
                        note(ui, why, l.warn);
                    }
                    if y.refresh_token.is_empty() {
                        note(
                            ui,
                            "Sign in with the Google account of your channel: Snapera shows a code, you type it at \
                             Google, and Snapera listens to your live chat. It only asks to read.",
                            l.text_faint,
                        );
                    }
                    ui.horizontal(|ui| {
                        let label = if y.refresh_token.is_empty() { "Sign in to YouTube" } else { "Connect" };
                        if primary_button(ui, l, label).clicked() {
                            actions.push(Action::YouTubeConnect);
                        }
                        if !y.refresh_token.is_empty()
                            && button(ui, l, "Forget sign-in")
                                .on_hover_text("Snapera forgets the channel; signing in again takes a new code")
                                .clicked()
                        {
                            actions.push(Action::YouTubeForget);
                        }
                    });
                }
            }
            row(ui, l, "At start", |ui| {
                toggle(ui, l, &mut y.connect_at_start);
                ui.label(
                    RichText::new("Connect when Snapera starts, once signed in")
                        .color(l.text_faint)
                        .small(),
                );
            });
            if info.youtube_units > 0 {
                note(
                    ui,
                    &format!(
                        "Used about {} of Google's 10,000 daily units since Snapera started (everyone using \
                         Snapera's sign-in shares them).",
                        info.youtube_units
                    ),
                    l.text_faint,
                );
            }
        },
    );
}

/// The amount box of triggers that need at least so many.
fn at_least_row(ui: &mut Ui, l: &Look, label: &str, value: &mut u32, unit: &str) {
    row(ui, l, label, |ui| {
        ui.add(egui::DragValue::new(value).range(1..=1_000_000).speed(1.0).suffix(unit));
    });
}

fn trigger_editor(
    ui: &mut Ui,
    l: &Look,
    trigger: &mut Trigger,
    props: &[String],
    info: &PanelInfo,
    platform: Platform,
    used: &[(String, String)],
) {
    row(ui, l, "Name", |ui| {
        ui.add(egui::TextEdit::singleline(&mut trigger.name).desired_width(ui.available_width()));
    });
    // When
    type Kind = (&'static str, fn() -> When);
    const YOUTUBE: [Kind; 4] = [
        ("A chat command", || When::new_for(Platform::YouTube)),
        ("A Super Chat or Super Sticker", || When::SuperChat { at_least: 1.0 }),
        ("A new member", || When::Member),
        ("Gifted memberships", || When::GiftMembers { at_least: 1 }),
    ];
    const TWITCH: [Kind; 7] = [
        ("A chat command", When::default),
        ("A channel point reward", || When::Redeem { reward: String::new() }),
        ("A follow", || When::Follow),
        ("A sub", || When::Subscribe),
        ("Gifted subs", || When::GiftSubs { at_least: 1 }),
        ("A raid", || When::Raid { at_least: 1 }),
        ("Bits", || When::Bits { at_least: 100 }),
    ];
    // Every platform's, in one list: first what goes for all of them.
    const STREAM: [Kind; 19] = [
        ("Any platform: a chat command", || When::new_for(Platform::All)),
        ("Any platform: a new sub or member", || When::AnySub),
        ("Any platform: gifted subs or memberships", || When::AnyGift { at_least: 1 }),
        ("Twitch: a chat command", TWITCH[0].1),
        ("Twitch: a channel point reward", TWITCH[1].1),
        ("Twitch: a follow", TWITCH[2].1),
        ("Twitch: a sub", TWITCH[3].1),
        ("Twitch: gifted subs", TWITCH[4].1),
        ("Twitch: a raid", TWITCH[5].1),
        ("Twitch: bits", TWITCH[6].1),
        ("YouTube: a chat command", YOUTUBE[0].1),
        ("YouTube: a Super Chat or Super Sticker", YOUTUBE[1].1),
        ("YouTube: a new member", YOUTUBE[2].1),
        ("YouTube: gifted memberships", YOUTUBE[3].1),
        ("Kick: a chat command", || When::new_for(Platform::Kick)),
        ("Kick: a follow", || When::KickFollow),
        ("Kick: a sub", || When::KickSub),
        ("Kick: gifted subs", || When::KickGift { at_least: 1 }),
        ("A key on your keyboard (or another program)", || When::new_for(Platform::Local)),
    ];
    let _ = platform;
    let kinds: &[Kind] = &STREAM;
    let kind = match trigger.when {
        When::Shortcut { .. } => 18,
        When::KickFollow => 15,
        When::KickSub => 16,
        When::KickGift { .. } => 17,
        When::AnyCommand { .. } => 0,
        When::AnySub => 1,
        When::AnyGift { .. } => 2,
        When::KickCommand { .. } => 14,
        When::YouTubeCommand { .. } => 10,
        When::SuperChat { .. } => 11,
        When::Member => 12,
        When::GiftMembers { .. } => 13,
        When::ChatCommand { .. } => 3,
        When::Redeem { .. } => 4,
        When::Follow => 5,
        When::Subscribe => 6,
        When::GiftSubs { .. } => 7,
        When::Raid { .. } => 8,
        When::Bits { .. } => 9,
    };
    row(ui, l, "When", |ui| {
        egui::ComboBox::from_id_salt("trigger_when")
            .width(ui.available_width())
            .selected_text(kinds[kind].0)
            .show_ui(ui, |ui| {
                for (i, (name, make)) in kinds.iter().enumerate() {
                    if ui.selectable_label(i == kind, *name).clicked() && i != kind {
                        trigger.when = make();
                    }
                }
            });
    });
    match &mut trigger.when {
        When::ChatCommand { command, who } => {
            row(ui, l, "Command", |ui| {
                ui.add(
                    egui::TextEdit::singleline(command)
                        .desired_width(ui.available_width())
                        .hint_text("!wave"),
                );
            });
            row(ui, l, "From", |ui| {
                segmented(
                    ui,
                    l,
                    who,
                    &[
                        (Who::Everyone, "Anyone"),
                        (Who::Subscribers, "Subs"),
                        (Who::Moderators, "Mods"),
                        (Who::Broadcaster, "Only me"),
                    ],
                );
            });
        }
        When::Redeem { reward } => {
            row(ui, l, "Reward", |ui| {
                ui.add(
                    egui::TextEdit::singleline(reward)
                        .desired_width(ui.available_width())
                        .hint_text("The reward's title, as on Twitch"),
                );
            });
        }
        When::GiftSubs { at_least } | When::KickGift { at_least } => at_least_row(ui, l, "At least", at_least, " subs"),
        When::Raid { at_least } => at_least_row(ui, l, "At least", at_least, " viewers"),
        When::Bits { at_least } => at_least_row(ui, l, "At least", at_least, " bits"),
        When::YouTubeCommand { command, who } => {
            row(ui, l, "Command", |ui| {
                ui.add(
                    egui::TextEdit::singleline(command)
                        .desired_width(ui.available_width())
                        .hint_text("!wave"),
                );
            });
            row(ui, l, "From", |ui| {
                segmented(
                    ui,
                    l,
                    who,
                    &[
                        (Who::Everyone, "Anyone"),
                        (Who::Subscribers, "Members"),
                        (Who::Moderators, "Mods"),
                        (Who::Broadcaster, "Only me"),
                    ],
                );
            });
        }
        When::SuperChat { at_least } => {
            row(ui, l, "At least", |ui| {
                ui.add(egui::DragValue::new(at_least).range(0.0..=100_000.0).speed(0.5).fixed_decimals(2));
            });
            ui.label(
                RichText::new("In whatever money it was sent in: 5 means $5, €5 or ¥5 alike.")
                    .color(l.text_faint)
                    .small(),
            );
        }
        When::GiftMembers { at_least } => at_least_row(ui, l, "At least", at_least, " memberships"),
        When::Follow | When::Subscribe | When::Member | When::AnySub | When::KickFollow | When::KickSub => {}
        When::AnyGift { at_least } => at_least_row(ui, l, "At least", at_least, " gifted"),
        When::AnyCommand { command, who } | When::KickCommand { command, who } => {
            row(ui, l, "Command", |ui| {
                ui.add(egui::TextEdit::singleline(command).desired_width(ui.available_width()).hint_text("!wave"));
            });
            row(ui, l, "From", |ui| {
                segmented(
                    ui,
                    l,
                    who,
                    &[(Who::Everyone, "Anyone"), (Who::Subscribers, "Subs / members"), (Who::Moderators, "Mods"), (Who::Broadcaster, "Only me")],
                );
            });
        }
        When::Shortcut { key } => {
            let record_id = egui::Id::new("record_trigger_key");
            let shown = crate::shortcuts::key_name(key);
            row(ui, l, "Hotkey", |ui| {
                let text = shown.clone().unwrap_or_else(|| "Click to set a hotkey".to_owned());
                let color = if shown.is_some() { l.text } else { l.text_dim };
                let boxed = ui
                    .add(egui::Button::new(RichText::new(text).color(color).strong()).min_size(Vec2::new(l.text_size * 12.0, ui.spacing().interact_size.y)).corner_radius(radius(l.control_radius)))
                    .on_hover_text("Click, then press the key (with Ctrl, Shift or Alt if you like)");
                if boxed.clicked() {
                    ui.data_mut(|d| d.insert_temp(record_id, trigger.id));
                }
                if shown.is_some() && button(ui, l, "Clear").clicked() {
                    key.clear();
                }
            });
            if ui.data(|d| d.get_temp::<u64>(record_id)) == Some(trigger.id) {
                crate::shortcuts::recording_now();
                let mut close = ui.input(|i| i.key_pressed(egui::Key::Escape));
                let modal = egui::Modal::new(egui::Id::new("record_trigger_key_modal")).show(ui.ctx(), |ui| {
                    ui.set_width(l.text_size * 24.0);
                    ui.label(RichText::new("Record a hotkey").color(l.text).strong());
                    ui.add_space(6.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new("Press the key now: a letter, a digit, a number-pad digit or F1 to F24, with Ctrl, Shift or Alt held if you like.").color(l.text_dim),
                        )
                        .wrap(),
                    );
                    ui.add_space(8.0);
                    if button(ui, l, "Cancel (Esc)").clicked() {
                        close = true;
                    }
                });
                if let Some(pressed) = crate::shortcuts::held_now().filter(|_| !close) {
                    *key = pressed;
                    close = true;
                }
                if close || modal.should_close() {
                    ui.data_mut(|d| d.remove::<u64>(record_id));
                }
            }
            let name = crate::shortcuts::key_name(key);
            if let Some(name) = &name {
                if let Some((_, other)) = used.iter().find(|(k, _)| k == name) {
                    ui.add(egui::Label::new(RichText::new(format!("{name} is already the hotkey of \"{other}\": both will go.")).color(l.warn).small()).wrap());
                }
                if let Some(warning) = crate::shortcuts::key_warning(key) {
                    ui.add(egui::Label::new(RichText::new(warning).color(l.warn).small()).wrap());
                }
            }
            let (text, color) = match name {
                None => ("No hotkey: it goes only when asked for by another program, by its name.".to_owned(), l.text_faint),
                Some(name) => (format!("Goes when you press {name}, in any program."), l.good),
            };
            ui.add(egui::Label::new(RichText::new(text).color(color).small()).wrap());
        }
    }

    // Do
    let doing = match trigger.then {
        Then::Scene { .. } => 0,
        Then::Pose { .. } => 1,
        Then::Prop { show: true, .. } => 2,
        Then::Prop { show: false, .. } => 3,
        Then::Animation { .. } => 4,
        Then::Avatar { .. } => 5,
        Then::Part { piece: false, on: true, .. } => 6,
        Then::Part { piece: false, on: false, .. } => 7,
        Then::Part { piece: true, on: true, .. } => 8,
        Then::Part { piece: true, on: false, .. } => 9,
    };
    let names = [
        "Load a scene",
        "Take a scene's pose",
        "Show a prop",
        "Hide a prop",
        "Play an animation",
        "Switch to another avatar",
        "Turn one of the avatar's switches on",
        "Turn one of the avatar's switches off",
        "Show a piece of the avatar",
        "Hide a piece of the avatar",
    ];
    row(ui, l, "Do", |ui| {
        egui::ComboBox::from_id_salt("trigger_do")
            .width(ui.available_width())
            .selected_text(names[doing])
            .show_ui(ui, |ui| {
                for (i, name) in names.iter().enumerate() {
                    if ui.selectable_label(i == doing, *name).clicked() && i != doing {
                        // What was picked carries over where it can.
                        let (file, prop) = match &trigger.then {
                            Then::Scene { file } | Then::Pose { file } => (file.clone(), String::new()),
                            Then::Prop { name, .. } => (String::new(), name.clone()),
                            Then::Animation { .. } | Then::Avatar { .. } | Then::Part { .. } => (String::new(), String::new()),
                        };
                        let clip = match &trigger.then {
                            Then::Animation { file } => file.clone(),
                            Then::Avatar { animation, .. } => animation.clone(),
                            _ => String::new(),
                        };
                        // (A switch or a piece stays picked between on and
                        // off, and show and hide.)
                        let part = match &trigger.then {
                            Then::Part { name, piece, .. } if *piece == (i >= 8) => name.clone(),
                            _ => String::new(),
                        };
                        trigger.then = match i {
                            6..=9 => Then::Part { name: part, piece: i >= 8, on: i % 2 == 0 },
                            0 => Then::Scene { file },
                            1 => Then::Pose { file },
                            4 => Then::Animation { file: clip },
                            5 => Then::Avatar { file: String::new(), animation: clip },
                            2 => Then::Prop { name: prop, show: true },
                            _ => Then::Prop { name: prop, show: false },
                        };
                    }
                }
            });
    });
    match &mut trigger.then {
        Then::Scene { file } | Then::Pose { file } => {
            row(ui, l, "Scene", |ui| {
                let shown = if file.is_empty() {
                    "Pick a scene".to_owned()
                } else {
                    crate::library::scene_name(file).to_owned()
                };
                egui::ComboBox::from_id_salt("trigger_scene")
                    .width(ui.available_width())
                    .selected_text(shown)
                    .show_ui(ui, |ui| {
                        for entry in info.scene_files {
                            if ui.selectable_label(*file == entry.file, &entry.name).clicked() {
                                file.clone_from(&entry.file);
                            }
                        }
                    });
            });
            if info.scene_files.is_empty() {
                ui.label(
                    RichText::new("This avatar has no saved scenes yet: save one in Scene.")
                        .color(l.text_faint)
                        .small(),
                );
            }
        }
        Then::Animation { file } => {
            row(ui, l, "Animation", |ui| {
                let shown = info.clips.iter().find(|(f, _)| f == file).map_or("Pick an animation", |(_, name)| name.as_str()).to_owned();
                egui::ComboBox::from_id_salt("trigger_clip").width(ui.available_width()).selected_text(shown).show_ui(ui, |ui| {
                    for (clip, name) in info.clips {
                        if ui.selectable_label(file == clip, name).clicked() {
                            file.clone_from(clip);
                        }
                    }
                });
            });
            if info.clips.is_empty() {
                ui.label(RichText::new("No animations yet: add one in Avatar & pose, Animations.").color(l.text_faint).small());
            }
        }
        Then::Avatar { file, animation } => {
            row(ui, l, "Avatar", |ui| {
                let shown = if file.is_empty() { "Pick an avatar".to_owned() } else { crate::settings::avatar_key(file) };
                egui::ComboBox::from_id_salt("trigger_avatar").width(ui.available_width()).selected_text(shown).show_ui(ui, |ui| {
                    for entry in info.avatars {
                        if ui.selectable_label(*file == entry.file, &entry.name).clicked() {
                            file.clone_from(&entry.file);
                        }
                    }
                });
            });
            row(ui, l, "Then play", |ui| {
                let shown = info.clips.iter().find(|(f, _)| f == animation).map_or("Nothing", |(_, name)| name.as_str()).to_owned();
                egui::ComboBox::from_id_salt("trigger_avatar_clip").width(ui.available_width()).selected_text(shown).show_ui(ui, |ui| {
                    if ui.selectable_label(animation.is_empty(), "Nothing").clicked() {
                        animation.clear();
                    }
                    for (clip, name) in info.clips {
                        if ui.selectable_label(animation == clip, name).clicked() {
                            animation.clone_from(clip);
                        }
                    }
                });
            });
            ui.add(
                egui::Label::new(
                    RichText::new("With a time under Lasts, the avatar you had comes back after it. The other avatar has its own triggers: this one isn't among them unless you import it there.")
                        .color(l.text_faint)
                        .small(),
                )
                .wrap(),
            );
        }
        Then::Part { name, piece, .. } => {
            let has = crate::parts::current();
            let list: Vec<&String> = if *piece { has.parts.iter().map(|(n, _)| n).collect() } else { has.toggles.iter().map(|t| &t.name).collect() };
            row(ui, l, if *piece { "Piece" } else { "Switch" }, |ui| {
                let shown = if name.is_empty() { if *piece { "Pick a piece" } else { "Pick a switch" }.to_owned() } else { crate::translate::shown(name) };
                egui::ComboBox::from_id_salt("trigger_part").width(ui.available_width()).selected_text(shown).show_ui(ui, |ui| {
                    for one in &list {
                        if ui.selectable_label(name == *one, crate::translate::shown(one)).clicked() {
                            name.clone_from(one);
                        }
                    }
                });
            });
            let note = if list.is_empty() && !*piece {
                "This avatar has no switches of its own. Avatars added from Unity packages bring the ones in their VRChat menu."
            } else {
                "Of the avatar in use (Avatar & pose, Parts). On another avatar the trigger does nothing unless it has one of the same name."
            };
            ui.add(egui::Label::new(RichText::new(note).color(l.text_faint).small()).wrap());
        }
        Then::Prop { name, .. } => {
            row(ui, l, "Prop", |ui| {
                let shown = if name.is_empty() { "Pick a prop" } else { name.as_str() }.to_owned();
                egui::ComboBox::from_id_salt("trigger_prop")
                    .width(ui.available_width())
                    .selected_text(shown)
                    .show_ui(ui, |ui| {
                        for prop in props {
                            if ui.selectable_label(name == prop, prop).clicked() {
                                name.clone_from(prop);
                            }
                        }
                    });
            });
            ui.label(
                RichText::new("By name, in whichever scene is loaded when it happens.")
                    .color(l.text_faint)
                    .small(),
            );
        }
    }
    slider_row(ui, l, "Lasts", &mut trigger.seconds, 0.0..=120.0, " s", 0);
    ui.label(
        RichText::new(if trigger.seconds <= 0.0 {
            "0 = it stays that way."
        } else {
            "Then everything goes back to how it was."
        })
        .color(l.text_faint)
        .small(),
    );
    slider_row(ui, l, "Rest", &mut trigger.cooldown, 0.0..=300.0, " s", 0);
    ui.label(
        RichText::new("The least time before it can go again.")
            .color(l.text_faint)
            .small(),
    );
}

/// Signed in: whether Snapera is listening to the channel, and a button to
/// start or stop. (The sign-in itself is in Settings.)
fn listening_row(ui: &mut Ui, l: &Look, state: &mut PanelState, info: &PanelInfo, actions: &mut Vec<Action>, platform: Platform) {
    let (dot, text, listening) = match platform {
        Platform::Twitch => match &info.twitch {
            TwitchStatus::Connected { login, .. } => (l.good, format!("Listening to {login}"), true),
            TwitchStatus::Starting => (l.accent, "Connecting…".to_owned(), true),
            TwitchStatus::Reconnecting => (l.warn, "Connecting again…".to_owned(), true),
            _ => (l.text_faint, "Not connected".to_owned(), false),
        },
        Platform::YouTube => match &info.youtube {
            YouTubeStatus::Connected { channel } => (l.good, format!("Listening to {channel}"), true),
            YouTubeStatus::Waiting { channel } => (l.warn, format!("{channel}: not live yet (it looks every few minutes; Disconnect and Connect looks now)"), true),
            YouTubeStatus::Starting => (l.accent, "Connecting…".to_owned(), true),
            YouTubeStatus::Reconnecting => (l.warn, "Connecting again…".to_owned(), true),
            _ => (l.text_faint, "Not connected".to_owned(), false),
        },
        // (Nothing to listen to here: not shown.)
        Platform::Local | Platform::Kick | Platform::All => return,
    };
    ui.horizontal(|ui| {
        chip(ui, l, dot, &text);
        let (connect, disconnect) = match platform {
            Platform::YouTube => (Action::YouTubeConnect, Action::YouTubeDisconnect),
            _ => (Action::TwitchConnect, Action::TwitchDisconnect),
        };
        if listening {
            if button(ui, l, "Disconnect").clicked() {
                actions.push(disconnect);
            }
        } else if primary_button(ui, l, "Connect").clicked() {
            actions.push(connect);
        }
        if ui.add(egui::Button::new(RichText::new("Sign-in settings…").color(l.text_faint).small()).frame(false)).clicked() {
            state.section = Section::Settings;
        }
    });
}

/// The library's animations: play one on the avatar, add one.
fn animations_card(ui: &mut Ui, l: &Look, state: &mut PanelState, info: &PanelInfo, actions: &mut Vec<Action>) {
    let mut add = false;
    card(
        ui,
        l,
        "Animations",
        |ui| add = primary_button(ui, l, "+ Add animation").clicked(),
        |ui| {
            if let Some(problem) = info.clip_problem {
                ui.add(egui::Label::new(RichText::new(problem).color(l.warn).small()).wrap());
            }
            if info.clips.is_empty() {
                ui.add(
                    egui::Label::new(
                        RichText::new("None yet. Add a .vrma file (VRM's animation format: VRoid Hub and BOOTH have free ones) or a .glb with an animation in it (Mixamo's, exported with its skeleton). It plays on whatever avatar is in use, and a trigger can play it.")
                            .color(l.text_faint)
                            .small(),
                    )
                    .wrap(),
                );
                return;
            }
            row(ui, l, "Loop", |ui| {
                toggle(ui, l, &mut state.loop_clips);
                ui.label(RichText::new("Play on and on until stopped").color(l.text_dim).small());
            });
            for (file, name) in info.clips {
                let playing = info.clip_playing.is_some_and(|(f, _)| f == file);
                ui.horizontal(|ui| {
                    if playing {
                        if button(ui, l, "Stop").clicked() {
                            actions.push(Action::StopAnimation);
                        }
                    } else if button(ui, l, "Play").clicked() {
                        actions.push(Action::PlayAnimation(file.clone(), state.loop_clips));
                    }
                    ui.label(RichText::new(name).color(if playing { l.accent } else { l.text }));
                    if let Some((_, progress)) = info.clip_playing.filter(|_| playing) {
                        ui.add(egui::ProgressBar::new(progress).desired_width(l.text_size * 8.0).desired_height(4.0));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if button(ui, l, "Remove").clicked() {
                            state.confirm_remove_clip = Some(file.clone());
                        }
                    });
                });
                if state.confirm_remove_clip.as_deref() == Some(file.as_str()) {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(format!("Remove {name}? The file goes to the Recycle Bin. A trigger that plays it will do nothing until another is picked for it.")).color(l.warn));
                        if primary_button(ui, l, "Remove").clicked() {
                            actions.push(Action::RemoveAnimation(file.clone()));
                            state.confirm_remove_clip = None;
                        }
                        if button(ui, l, "Cancel").clicked() {
                            state.confirm_remove_clip = None;
                        }
                    });
                }
            }
            ui.add(
                egui::Label::new(
                    RichText::new("An animation turns the bones it has, over tracking, and gives them back when it ends. The avatar stays in its place.")
                        .color(l.text_faint)
                        .small(),
                )
                .wrap(),
            );
        },
    );
    if add {
        actions.push(Action::AddAnimation);
    }
}

/// The scene's camera, lights and background (kept with the scene).
fn scene_look_cards(
    ui: &mut Ui,
    l: &Look,
    output: &mut OutputSettings,
    background_image: &mut String,
    camera_locked: &mut bool,
    state: &mut PanelState,
    info: &PanelInfo,
    actions: &mut Vec<Action>,
) {
    section_title(ui, l, "Camera, light and background");
    ui.add(
        egui::Label::new(RichText::new("Part of the scene: saved with it, and brought back when it's loaded.").color(l.text_faint).small()).wrap(),
    );
    ui.add_space(6.0);
    let mut locked = *camera_locked;
    card(
        ui,
        l,
        "Framing",
        |ui| lock_toggle(ui, l, Locks::Camera, &mut locked),
        |ui| {
            ui.add_enabled_ui(!*camera_locked, |ui| {
            slider_row(
                ui,
                l,
                "Distance",
                &mut output.camera_distance,
                0.3..=6.0,
                " m",
                2,
            );
            slider_row(
                ui,
                l,
                "Height",
                &mut output.camera_height,
                0.0..=2.5,
                " m",
                2,
            );
            slider_row(
                ui,
                l,
                "Field of view",
                &mut output.camera_fov,
                10.0..=90.0,
                "°",
                0,
            );
            slider_row(ui, l, "Turn", &mut output.camera_yaw, -180.0..=180.0, "°", 0);
            slider_row(ui, l, "Tilt", &mut output.camera_pitch, -60.0..=60.0, "°", 0);
            slider_row(ui, l, "Side", &mut output.camera_side, -2.0..=2.0, " m", 2);
            });
            ui.add(
                egui::Label::new(
                    RichText::new("Turn and Tilt move the camera round the avatar; Side slides it. By mouse, over the picture: hold the right button to turn, the middle one (or Shift and the right) to slide, Shift and the wheel for nearer and farther. Dragging the avatar and the face cutouts are made for the view from the front.")
                        .color(l.text_faint)
                        .small(),
                )
                .wrap(),
            );
        },
    );
    *camera_locked = locked;
    ui.add_space(10.0);
    card(
        ui,
        l,
        "Lighting",
        |_| {},
        |ui| {
            slider_row(
                ui,
                l,
                "Key light",
                &mut output.light_intensity,
                0.0..=40_000.0,
                " lx",
                0,
            );
            slider_row(
                ui,
                l,
                "Light turn",
                &mut output.light_yaw,
                -180.0..=180.0,
                "°",
                0,
            );
            slider_row(
                ui,
                l,
                "Light height",
                &mut output.light_pitch,
                0.0..=90.0,
                "°",
                0,
            );
            slider_row(ui, l, "Ambient", &mut output.ambient, 0.0..=3000.0, "", 0);
            color_row(ui, l, "Light color", &mut output.light_color, state.hex("light"), false);
        },
    );
    ui.add_space(10.0);
    card(
        ui,
        l,
        "Background",
        |_| {},
        |ui| {
            row(ui, l, "Presets", |ui| {
                for (color, name) in KEY_COLORS {
                    if swatch(ui, l, color, output.background == color, name).clicked() {
                        output.background = color;
                    }
                }
            });
            color_row(
                ui,
                l,
                "Color",
                &mut output.background,
                state.hex("background"),
                true,
            );
            row(ui, l, "Picture", |ui| {
                if button(ui, l, if background_image.is_empty() { "Pick a picture…" } else { "Pick another…" }).clicked() {
                    actions.push(Action::PickBackground);
                }
                if !background_image.is_empty() {
                    if button(ui, l, "Remove").clicked() {
                        background_image.clear();
                    }
                    let name = background_image.rsplit('/').next().unwrap_or("");
                    ui.add(egui::Label::new(RichText::new(name).color(l.text_dim).small()).truncate());
                }
            });
            let note = match (info.background_problem, background_image.is_empty(), output.transparent) {
                (Some(problem), ..) => Some((problem.to_owned(), l.warn)),
                (None, false, true) => Some(("Not shown while the background is see-through (Spout).".to_owned(), l.text_faint)),
                (None, false, false) => Some(("Shown behind the avatar, in place of the color. It fills the picture; what doesn't fit is cut off.".to_owned(), l.text_faint)),
                (None, true, _) => None,
            };
            if let Some((text, color)) = note {
                ui.add(egui::Label::new(RichText::new(text).color(color).small()).wrap());
            }
        },
    );
}

/// The VR section: a headset from SteamVR, body trackers by VMC (see
/// `crate::steamvr` and `crate::remote`).
fn vr_cards(ui: &mut Ui, l: &Look, r: &mut crate::remote::RemoteSettings, info: &PanelInfo) {
    let note = |ui: &mut Ui, text: &str, color| {
        ui.add(egui::Label::new(RichText::new(text).color(color).small()).wrap());
    };
    let mut recenter = false;
    card(ui, l, "VR headset (SteamVR)", |_| {}, |ui| {
        row(ui, l, "Use it", |ui| {
            toggle(ui, l, &mut r.steamvr);
            ui.label(RichText::new("The headset turns the head, the controllers move the hands").color(l.text_dim).small());
        });
        if r.steamvr {
            if !info.remote_notes.2.is_empty() {
                note(ui, info.remote_notes.2, l.accent);
            }
            row(ui, l, "Ahead", |ui| {
                recenter = button(ui, l, "I'm facing forward now").on_hover_text("Takes the way you're looking as straight ahead").clicked();
            });
        }
        note(
            ui,
            "Works with every headset that runs through SteamVR: Valve Index, HTC Vive, Meta Quest (Link, Air Link, Steam \
             Link or Virtual Desktop), Oculus Rift, Windows Mixed Reality, Pico, and Apple Vision Pro with ALVR. Start \
             SteamVR first, with the headset on. Snapera shows nothing in the headset; it only reads where it and the \
             controllers are. Your mouth follows the microphone. Waist and foot trackers go through VMC, below.",
            l.text_faint,
        );
    });
    if recenter {
        crate::steamvr::recenter();
    }
    ui.add_space(10.0);
    card(ui, l, "VR and body trackers (VMC)", |_| {}, |ui| {
        row(ui, l, "Receive", |ui| {
            toggle(ui, l, &mut r.vmc_in);
            ui.label(RichText::new("Another program moves the avatar").color(l.text_dim).small());
        });
        if r.vmc_in {
            row(ui, l, "Port", |ui| {
                ui.add(egui::DragValue::new(&mut r.vmc_in_port).range(1024..=65535).speed(0.0));
                ui.label(RichText::new("39539 is what most programs send to").color(l.text_faint).small());
            });
            if !info.remote_notes.0.is_empty() {
                note(ui, info.remote_notes.0, l.accent);
            }
        }
        note(
            ui,
            "For a VR headset, controllers and body trackers: run Virtual Motion Capture (SteamVR) or SlimeVR, switch on its \
             \"OSC motion sender\" (VMC protocol) to this computer, port 39539, and switch Receive on here. VSeeFace, \
             Warudo, iPhone and mocap-suit apps that speak VMC work the same way. The bones they send turn the avatar's; \
             the rest (webcam face, voice, props) carries on. Where the body stands in the room isn't taken: the avatar \
             stays where the scene has it.",
            l.text_faint,
        );
        row(ui, l, "Send", |ui| {
            toggle(ui, l, &mut r.vmc_out);
            ui.label(RichText::new("Snapera's pose goes to another program").color(l.text_dim).small());
        });
        if r.vmc_out {
            row(ui, l, "To", |ui| {
                ui.add(egui::TextEdit::singleline(&mut r.vmc_out_to).desired_width(l.text_size * 12.0).hint_text("127.0.0.1:39540"));
            });
        }
    });
    ui.add_space(10.0);
    card(ui, l, "If it's the wrong way round", |_| {}, |ui| {
        row(ui, l, "Mirror", |ui| {
            toggle(ui, l, &mut r.mirror);
            ui.label(RichText::new("Swap left and right: like a mirror, as the webcam does it").color(l.text_dim).small());
        });
    });
}

/// The phone's face in place of the webcam's (see `crate::remote`).
fn iphone_card(ui: &mut Ui, l: &Look, r: &mut crate::remote::RemoteSettings, info: &PanelInfo) {
    let note = |ui: &mut Ui, text: &str, color| {
        ui.add(egui::Label::new(RichText::new(text).color(color).small()).wrap());
    };
    card(ui, l, "iPhone face tracking", |_| {}, |ui| {
        row(ui, l, "Use it", |ui| {
            toggle(ui, l, &mut r.iphone);
            ui.label(RichText::new("The phone's face in place of the webcam's").color(l.text_dim).small());
        });
        if r.iphone {
            row(ui, l, "Phone", |ui| {
                ui.add(egui::TextEdit::singleline(&mut r.iphone_address).desired_width(l.text_size * 12.0).hint_text("192.168.1.23"));
            });
            if !info.remote_notes.1.is_empty() {
                note(ui, info.remote_notes.1, l.accent);
            }
        }
        note(
            ui,
            "With the iFacialMocap app (iPhone or iPad with Face ID) on the same network: open the app, type the address \
             it shows here, and switch this on. Windows may ask to let Snapera through the firewall. The webcam still \
             tracks your hands.",
            l.text_faint,
        );
        if r.iphone {
            row(ui, l, "Mirror", |ui| {
                toggle(ui, l, &mut r.mirror);
                ui.label(RichText::new("Swap left and right, if the face comes out the wrong way round (shared with VR)").color(l.text_dim).small());
            });
        }
    });
}

/// Kick: the channel's name, and whether Snapera is listening to its chat.
fn kick_card(ui: &mut Ui, l: &Look, settings: &mut Settings, info: &PanelInfo, actions: &mut Vec<Action>) {
    use crate::kick::Status;
    card(ui, l, "Kick", |_| {}, |ui| {
        let k = &mut settings.kick;
        let (dot, text, listening) = match &info.kick {
            Status::Connected { channel } => (l.good, format!("Listening to {channel}"), true),
            Status::Starting => (l.accent, "Connecting…".to_owned(), true),
            Status::Reconnecting => (l.warn, "Connecting again…".to_owned(), true),
            _ => (l.text_faint, "Not connected".to_owned(), false),
        };
        row(ui, l, "Channel", |ui| {
            let before = k.channel.clone();
            ui.add_enabled(!listening, egui::TextEdit::singleline(&mut k.channel).desired_width(l.text_size * 12.0).hint_text("your channel's name"));
            if k.channel != before {
                // (Another channel has another chat room.)
                k.chatroom = 0;
            }
            chip(ui, l, dot, &text);
            if listening {
                if button(ui, l, "Disconnect").clicked() {
                    actions.push(Action::KickDisconnect);
                }
            } else if primary_button(ui, l, "Connect").clicked() {
                actions.push(Action::KickConnect);
            }
        });
        row(ui, l, "At start", |ui| {
            toggle(ui, l, &mut k.connect_at_start);
            ui.label(RichText::new("Connect when Snapera starts").color(l.text_dim).small());
        });
        if let Status::Failed(why) = &info.kick {
            ui.add(egui::Label::new(RichText::new(why).color(l.warn).small()).wrap());
            row(ui, l, "Chat room", |ui| {
                ui.add(egui::DragValue::new(&mut k.chatroom).speed(0.0));
                ui.label(RichText::new("Its number, if Kick won't say: open kick.com/api/v2/channels/<name> in a browser and look for \"chatroom\":{\"id\":").color(l.text_faint).small());
            });
        }
        ui.add(
            egui::Label::new(
                RichText::new("No sign-in: Snapera listens to the channel's public chat, as Kick's own page does. Chat commands, follows, subs and gifted subs (Kick doesn't say who followed).")
                    .color(l.text_faint)
                    .small(),
            )
            .wrap(),
        );
    });
}

fn triggers_section(
    ui: &mut Ui,
    l: &Look,
    settings: &mut Settings,
    state: &mut PanelState,
    info: &PanelInfo,
    actions: &mut Vec<Action>,
    platform: Platform,
) {
    // (Every trigger is this list's: the streams' and the keys'.)
    let in_group = |_of: Platform| true;
    let _ = platform;
    {
        // Each platform: signing in shows only until it's done (and when it
        // went wrong); after that the sign-in lives in Settings, and this
        // is just whether Snapera is listening.
        for site in [Platform::Twitch, Platform::YouTube] {
            let (name, on, signed_in, settling) = match site {
                Platform::Twitch => (
                    "Twitch",
                    settings.online.twitch,
                    !settings.twitch.refresh_token.is_empty(),
                    matches!(info.twitch, TwitchStatus::Code { .. } | TwitchStatus::Failed(_)),
                ),
                _ => (
                    "YouTube",
                    settings.online.youtube,
                    !settings.youtube.refresh_token.is_empty(),
                    matches!(info.youtube, YouTubeStatus::Code { .. } | YouTubeStatus::Failed(_)),
                ),
            };
            // (One switched off in Settings isn't shown at all.)
            if !on {
                continue;
            }
            if signed_in && !settling {
                // (In a card of its own, like the others: a bare row
                // looked like the platform had gone.)
                card(ui, l, name, |_| {}, |ui| listening_row(ui, l, state, info, actions, site));
            } else if site == Platform::Twitch {
                twitch_card(ui, l, settings, info, actions);
            } else {
                youtube_card(ui, l, settings, info, actions);
            }
            ui.add_space(6.0);
        }
        if settings.online.kick {
            kick_card(ui, l, settings, info, actions);
        }
        let o = settings.online;
        if !(o.twitch || o.youtube || o.kick) {
            card(ui, l, "No platform is switched on", |_| {}, |ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new("Twitch, YouTube and Kick are all switched off in Settings, under Online features. Triggers can still be made and tried with Test.")
                            .color(l.text_faint)
                            .small(),
                    )
                    .wrap(),
                );
            });
        }
    }
    ui.add_space(6.0);
    {
        card(ui, l, "Keys and other programs", |_| {}, |ui| {
            ui.add(
                egui::Label::new(
                    RichText::new("A trigger can go on a key you press, in whatever program you're in: add one below and pick \"A key on your keyboard\".")
                        .color(l.text_faint)
                        .small(),
                )
                .wrap(),
            );
            row(ui, l, "Allow", |ui| {
                toggle(ui, l, &mut settings.control.api);
                ui.label(RichText::new("Programs on this computer may set triggers off").color(l.text_dim).small());
            });
            let address = format!("http://127.0.0.1:{}/trigger/", crate::shortcuts::API_PORT);
            ui.add(
                egui::Label::new(
                    RichText::new(format!(
                        "For a Stream Deck (its \"Website\" button, set to open in the background), a script or a bookmark: opening {address} followed by a trigger's name sets that trigger off, whichever kind it is. Only this computer can reach it, never the network."
                    ))
                    .color(l.text_faint)
                    .small(),
                )
                .wrap(),
            );
            if settings.control.listening() {
                if let Some(problem) = info.control_problem {
                    ui.label(RichText::new(problem).color(l.warn).small());
                }
                if let Some(trigger) = state.selected_trigger.and_then(|id| settings.triggers.iter().find(|t| t.id == id)) {
                    let link = format!("{address}{}", trigger.name.trim().replace(' ', "%20"));
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&link).color(l.text_dim).small());
                        if button(ui, l, "Copy").clicked() {
                            ui.ctx().copy_text(link.clone());
                        }
                    });
                }
                // Without a trigger: one thing, by its name.
                ui.add_space(4.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(
                            "Or one thing directly, with no trigger to make: change \"trigger\" in the address to scene, pose, prop, animation, avatar, switch (the avatar's own, like hat off) or piece, then its name. A prop, switch or piece goes the other way each time; add /show or /hide (/on or /off) to say which.",
                        )
                        .color(l.text_faint)
                        .small(),
                    )
                    .wrap(),
                );
                let base = format!("http://127.0.0.1:{}", crate::shortcuts::API_PORT);
                let example = settings.props.first().map_or_else(|| format!("{base}/scene/<name>"), |p| format!("{base}/prop/{}/hide", p.name.trim().replace(' ', "%20")));
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&example).color(l.text_dim).small());
                    if button(ui, l, "Copy").clicked() {
                        ui.ctx().copy_text(example.clone());
                    }
                });
            }
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(4.0);
            stream_deck_rows(ui, l, settings, info, actions);
        });
    }
    ui.add_space(10.0);

    let mut add = false;
    let props: Vec<String> = settings.props.iter().map(|p| p.name.clone()).collect();
    let others = settings.avatars_with_triggers();
    let mut import_from: Option<String> = None;
    card(
        ui,
        l,
        "Triggers",
        |ui| {
            add = primary_button(ui, l, "+ Add trigger").clicked();
            {
                egui::ComboBox::from_id_salt("import_triggers").selected_text("Import from…").width(l.text_size * 9.0).show_ui(ui, |ui| {
                    if others.is_empty() {
                        ui.label(RichText::new("No other avatar has triggers yet.\nThey show here once you've used another avatar.").color(l.text_dim).small());
                    }
                    for (name, count) in &others {
                        if ui.selectable_label(false, format!("{name} ({count})")).on_hover_text("Copies that avatar's triggers to this one").clicked() {
                            import_from = Some(name.clone());
                        }
                    }
                });
            }
        },
        |ui| {
            ui.label(RichText::new("This avatar's own: each avatar keeps its triggers.").color(l.text_faint).small());
            if !settings.triggers.iter().any(|t| in_group(t.when.platform())) {
                ui.add(
                    egui::Label::new(
                        RichText::new({
                            "A trigger makes something happen in Snapera when something happens on stream: a chat \
                             command shows a prop, a channel point reward or a Super Chat loads a scene, a raid \
                             changes the pose. One trigger can go for a command in any platform's chat. A trigger \
                             can also go on a key you press. Test tries one out without the stream."
                        })
                        .color(l.text_faint)
                        .small(),
                    )
                    .wrap(),
                );
            }
            for trigger in settings.triggers.iter_mut().filter(|t| in_group(t.when.platform())) {
                let selected = state.selected_trigger == Some(trigger.id);
                ui.horizontal(|ui| {
                    toggle(ui, l, &mut trigger.enabled);
                    let site = match trigger.when.platform() {
                        Platform::Twitch => "Twitch: ",
                        Platform::YouTube => "YouTube: ",
                        Platform::Kick | Platform::All | Platform::Local => "",
                    };
                    let detail = format!("{site}{} → {}", when_words(&trigger.when), then_words(&trigger.then));
                    ui.vertical(|ui| {
                        let item = list_item(ui, l, &trigger.name, &detail, selected);
                        let h = ui.spacing().interact_size.y;
                        let test = ui
                            .put(
                                egui::Rect::from_min_size(
                                    egui::pos2(item.rect.right() - 64.0, item.rect.center().y - h / 2.0),
                                    Vec2::new(56.0, h),
                                ),
                                egui::Button::new(RichText::new("Test").small()).corner_radius(radius(l.control_radius)),
                            )
                            .on_hover_text("Does it now, as if it had just happened on stream");
                        if test.clicked() {
                            actions.push(Action::TestTrigger(trigger.id));
                        } else if item.clicked() {
                            state.selected_trigger = if selected { None } else { Some(trigger.id) };
                        }
                    });
                });
            }
        },
    );
    if let Some(from) = import_from {
        settings.import_triggers(&from);
    }
    if add {
        let id = settings.triggers.iter().map(|t| t.id).max().unwrap_or(0) + 1;
        settings.triggers.push(Trigger {
            id,
            when: When::new_for(platform),
            ..Default::default()
        });
        state.selected_trigger = Some(id);
    }

    if let Some(index) = state
        .selected_trigger
        .and_then(|id| settings.triggers.iter().position(|t| t.id == id && in_group(t.when.platform())))
    {
        ui.add_space(10.0);
        let mut remove = false;
        let mut copy = false;
        // The other triggers' keys, to say when one is taken.
        let used: Vec<(String, String)> = settings
            .triggers
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != index)
            .filter_map(|(_, t)| match &t.when {
                When::Shortcut { key } => Some((crate::shortcuts::key_name(key)?, t.name.clone())),
                _ => None,
            })
            .collect();
        let trigger = &mut settings.triggers[index];
        card(
            ui,
            l,
            "Selected trigger",
            |ui| {
                copy = button(ui, l, "Copy").on_hover_text("Makes another trigger just like this one, to change from there").clicked();
                remove = button(ui, l, "Delete").clicked();
            },
            |ui| trigger_editor(ui, l, trigger, &props, info, platform, &used),
        );
        if copy {
            // Right under the one it's a copy of, and picked, ready to
            // change. (Everything is the same, its key or command too:
            // both go until one is changed.)
            let id = settings.triggers.iter().map(|t| t.id).max().unwrap_or(0) + 1;
            let mut twin = settings.triggers[index].clone();
            twin.id = id;
            twin.name = format!("{} copy", twin.name);
            settings.triggers.insert(index + 1, twin);
            state.selected_trigger = Some(id);
        } else if remove {
            settings.triggers.remove(index);
            state.selected_trigger = None;
        }
    }

    ui.add_space(10.0);
    card(
        ui,
        l,
        "Lately",
        |_| {},
        |ui| {
            if info.trigger_log.is_empty() {
                ui.label(
                    RichText::new({
                        "Nothing yet. Follows, subs, raids, bits, rewards, Super Chats and new members show here, chat that sets a trigger off, and keys pressed."
                    })
                        .color(l.text_faint)
                        .small(),
                );
            }
            for line in info.trigger_log.iter().take(12) {
                ui.add(egui::Label::new(RichText::new(line).color(l.text_dim).small()).truncate());
            }
        },
    );
}

/// One line of the DLSS prompt: a dot for where it stands, what's needed,
/// and what to do about it.
fn dlss_need(ui: &mut Ui, l: &Look, state: Option<bool>, title: &str, detail: &str, more: impl FnOnce(&mut Ui)) {
    let (color, mark) = match state {
        Some(true) => (l.good, "Ready"),
        Some(false) => (l.warn, "To do"),
        None => (l.text_faint, "Checked once the rest is ready"),
    };
    ui.horizontal(|ui| {
        let (dot, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
        ui.painter().circle_filled(dot.center(), 4.5, color);
        ui.label(RichText::new(title).font(bold(l.text_size)).color(l.text));
        ui.label(RichText::new(mark).color(color).small());
    });
    ui.indent(title, |ui| {
        ui.add(egui::Label::new(RichText::new(detail).color(l.text_dim).small()).wrap());
        ui.horizontal_wrapped(more);
    });
    ui.add_space(6.0);
}

/// What DLSS needs, with where each thing stands on this PC and links for
/// what's missing. Comes up by itself the first time DLSS is chosen while
/// something is still to do, and from "Setup help" beside the upscaler.
fn dlss_help(ctx: &Context, l: &Look, state: &mut PanelState, info: &PanelInfo, actions: &mut Vec<Action>) {
    if !state.dlss_help {
        return;
    }
    let n = info.upscale.dlss;
    let link = |ui: &mut Ui, text: &str, url: &str| {
        ui.hyperlink_to(RichText::new(text).color(l.accent).underline().small(), url)
            .on_hover_text(format!("Opens in your browser: {url}"));
    };
    // Over everything else, which is dimmed behind it. (Cards are see-through
    // glass elsewhere; this one is solid, to read over the preview.)
    ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, egui::Id::new("dlss_help_dim")))
        .rect_filled(ctx.content_rect(), 0.0, with_alpha(egui::Color32::BLACK, 0.5));
    egui::Area::new(egui::Id::new("dlss_help"))
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            theme::card(l).fill(with_alpha(l.background, 1.0)).show(ui, |ui| {
                ui.set_max_width(l.text_size * 34.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Setting up DLSS").font(bold(l.text_size * 1.15)).color(l.text));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(egui::Button::new(RichText::new("×").size(l.text_size * 1.3).color(l.text_faint)).frame(false))
                            .clicked()
                        {
                            state.dlss_help = false;
                        }
                    });
                });
                ui.add(
                    egui::Label::new(
                        RichText::new(if n.ready() {
                            "Everything DLSS needs is here."
                        } else {
                            "DLSS is NVIDIA's upscaler. It needs a few things that Snapera can't set up for \
                             you. Until they're all ready, Snapera uses FSR 1 instead."
                        })
                        .color(l.text_dim)
                        .small(),
                    )
                    .wrap(),
                );
                ui.add_space(8.0);
                let card = n.card_checked().then_some(n.available);
                dlss_need(
                    ui,
                    l,
                    card,
                    "A GeForce RTX graphics card",
                    "DLSS runs on NVIDIA GeForce RTX cards (20 series and newer). Other cards can use FSR.",
                    |ui| link(ui, "About DLSS and the cards that have it", crate::dlss::CARDS_URL),
                );
                dlss_need(
                    ui,
                    l,
                    card,
                    "A current NVIDIA driver",
                    "An old driver can stop DLSS from starting. NVIDIA's app updates it, or download the \
                     newest one.",
                    |ui| link(ui, "NVIDIA's driver downloads", crate::dlss::DRIVERS_URL),
                );
                dlss_need(
                    ui,
                    l,
                    Some(n.built_in),
                    "Snapera Live with DLSS",
                    if n.built_in {
                        "This copy of Snapera Live includes DLSS."
                    } else {
                        "This copy of Snapera Live was made without DLSS. You need the copy that includes it. \
                         (Building it yourself: start it with .\\run-dlss.cmd in the Snapera folder. Plain \
                         \"cargo run\" or \"cargo build\" makes the copy without DLSS again. See \
                         third_party\\README.md.)"
                    },
                    |_| {},
                );
                use crate::dlss::Fetch;
                let fetched = info.dlss_fetch == Fetch::Done;
                dlss_need(
                    ui,
                    l,
                    Some(n.library || fetched),
                    &format!("{} beside the program", crate::dlss::LIBRARY),
                    if n.library || fetched {
                        "NVIDIA's DLSS library is where it should be."
                    } else if n.built_in {
                        "NVIDIA's DLSS library has to be in the same folder as the Snapera Live program, and it isn't \
                         there. Snapera can download it from NVIDIA for you (about 30 MB)."
                    } else {
                        "NVIDIA's DLSS library has to be in the same folder as the Snapera Live program. It comes with \
                         the copy of Snapera Live that includes DLSS."
                    },
                    |ui| {
                        if n.library || fetched || !n.built_in {
                            return;
                        }
                        match &info.dlss_fetch {
                            Fetch::Running(done) => {
                                let percent = *done as f32 / crate::dlss::FETCH_BYTES as f32 * 100.0;
                                ui.label(
                                    RichText::new(format!("Downloading from NVIDIA… {percent:.0}%"))
                                        .color(l.accent)
                                        .small(),
                                );
                            }
                            other => {
                                if primary_button(ui, l, "Download it from NVIDIA").clicked() {
                                    actions.push(Action::FetchDlssLibrary);
                                }
                                link(ui, "NVIDIA's license for it", crate::dlss::LICENSE_URL);
                                if button(ui, l, "Open Snapera's folder").clicked() {
                                    actions.push(Action::OpenProgramFolder);
                                }
                                if let Fetch::Failed(why) = other {
                                    ui.end_row();
                                    ui.label(RichText::new(why).color(l.warn).small());
                                }
                            }
                        }
                    },
                );
                // (Once fetched, it's used from the next start.)
                let restart_done = n.vulkan && !fetched;
                dlss_need(
                    ui,
                    l,
                    Some(restart_done),
                    "Start Snapera Live again",
                    if fetched {
                        "The library is downloaded. Close Snapera Live and start it again: DLSS starts with it."
                    } else if n.vulkan {
                        "Snapera is running on the Vulkan renderer, which DLSS needs."
                    } else {
                        "DLSS needs the Vulkan renderer, which is picked when Snapera starts. With DLSS chosen, \
                         close Snapera Live and start it again."
                    },
                    |_| {},
                );
                ui.horizontal(|ui| {
                    if primary_button(ui, l, "Close").clicked() {
                        state.dlss_help = false;
                    }
                    ui.label(
                        RichText::new("Output → Performance → Setup help brings this back.")
                            .color(l.text_faint)
                            .small(),
                    );
                });
            });
        });
}

/// Ctrl + scroll, Ctrl + plus/minus and Ctrl + 0 change your interface size.
/// It is saved, and window-size scaling multiplies it.
fn handle_zoom_keys(ctx: &Context, theme: &mut ThemeSettings) {
    // egui's own keyboard zoom would fight the window scaling; use ours.
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
    let (delta, plus, minus, reset) = ctx.input(|i| {
        let cmd = i.modifiers.command;
        (
            i.zoom_delta(),
            cmd && (i.key_pressed(egui::Key::Plus) || i.key_pressed(egui::Key::Equals)),
            cmd && i.key_pressed(egui::Key::Minus),
            cmd && i.key_pressed(egui::Key::Num0),
        )
    });
    let mut scale = theme.ui_scale;
    if (delta - 1.0).abs() > f32::EPSILON {
        scale *= delta;
    }
    if plus {
        scale *= 1.1;
    }
    if minus {
        scale /= 1.1;
    }
    if reset {
        scale = 1.0;
    }
    let scale = scale.clamp(0.5, 2.5);
    if (scale - theme.ui_scale).abs() > 1e-4 {
        theme.ui_scale = scale;
    }
}

/// Largest rectangle with the aspect ratio of `size` that fits in `area`, centered.
fn fit(area: egui::Rect, size: Vec2) -> egui::Rect {
    if size.x <= 0.0 || size.y <= 0.0 {
        return area;
    }
    let scale = (area.width() / size.x).min(area.height() / size.y);
    egui::Rect::from_center_size(area.center(), size * scale)
}

fn output_image(ui: &mut Ui, rect: egui::Rect, info: &PanelInfo, rounding: egui::CornerRadius) {
    if let Some((texture, size)) = info.output {
        let image_rect = fit(rect, size);
        ui.put(
            image_rect,
            egui::Image::new(egui::load::SizedTexture::new(texture, image_rect.size()))
                .corner_radius(rounding),
        );
    }
}


/// The Stream Deck switch, what's on this PC, and installing the plugin
/// (in Triggers, and in the setup wizard).
pub(crate) fn stream_deck_rows(ui: &mut Ui, l: &Look, settings: &mut Settings, info: &PanelInfo, actions: &mut Vec<Action>) {
    use crate::streamdeck::Install;
    let (found, install) = &info.stream_deck;
    row(ui, l, "Stream Deck", |ui| {
        toggle(ui, l, &mut settings.control.stream_deck);
        ui.label(RichText::new("Buttons for Snapera on a Stream Deck").color(l.text_dim).small());
    });
    let bundled = crate::streamdeck::version();
    let (said, can_install) = match (found.app, &found.plugin) {
        (false, _) => (
            format!("No Stream Deck app found on this PC. The Snapera plugin needs Elgato's Stream Deck app, version {} or newer.", crate::streamdeck::NEEDS),
            false,
        ),
        (true, None) => ("The Stream Deck app is on this PC; the Snapera plugin isn't in it yet.".to_owned(), true),
        (true, Some(v)) if *v != bundled => (format!("The Snapera plugin {v} is in the Stream Deck app; this Snapera has {bundled}."), true),
        (true, Some(v)) => (format!("The Snapera plugin {v} is in the Stream Deck app: find Snapera Live in its list of actions."), false),
    };
    ui.add(egui::Label::new(RichText::new(said).color(l.text_faint).small()).wrap());
    if found.app {
        ui.horizontal(|ui| {
            let label = if found.plugin.is_some() { "Install the plugin again" } else { "Install the plugin" };
            let label = if can_install && found.plugin.is_some() { "Update the plugin" } else { label };
            if button(ui, l, label).clicked() {
                actions.push(Action::InstallStreamDeck);
            }
            match install {
                Install::Started if found.plugin.is_none() => {
                    ui.label(RichText::new("Opened: say yes in the Stream Deck app").color(l.accent).small());
                }
                Install::Failed(why) => {
                    ui.label(RichText::new(why).color(l.warn).small());
                }
                _ => {}
            }
        });
    }
    if settings.control.stream_deck {
        ui.add(
            egui::Label::new(
                RichText::new("On a button: pick what it does (a trigger, a scene, a prop, an animation, an avatar, or one of the avatar's switches) and which, from Snapera's own lists. Buttons for a prop or a switch light up while it's on. Snapera has to be running for them to work.")
                    .color(l.text_faint)
                    .small(),
            )
            .wrap(),
        );
    }
}

/// The live output beside the settings.
/// What a lock switch locks.
#[derive(Clone, Copy)]
enum Locks {
    Avatar,
    Scene,
    Camera,
}

/// A lock's name with a switch: locks the avatar's placement, or the props.
fn lock_toggle(ui: &mut Ui, l: &Look, what: Locks, locked: &mut bool) {
    let (name, on, hint) = match what {
        Locks::Avatar => (
            "Avatar lock",
            "Avatar locked",
            "Lock the avatar's position, size and turn: no dragging, sliders greyed out",
        ),
        Locks::Scene => (
            "Scene lock",
            "Scene locked",
            "Lock the props where they are: no dragging, no arrows or circles, no resizing, \
             re-attaching or deleting. Showing and hiding still works.",
        ),
        Locks::Camera => (
            "Camera lock",
            "Camera locked",
            "Lock the camera where it is: no turning, sliding or zooming by mouse over the picture, \
             and its Framing sliders greyed out. Loading a scene still brings its camera.",
        ),
    };
    toggle(ui, l, locked).on_hover_text(hint);
    ui.label(
        RichText::new(if *locked { on } else { name }).color(if *locked {
            l.accent
        } else {
            l.text_dim
        }),
    );
}

const AXIS_COLORS: [egui::Color32; 3] = [
    egui::Color32::from_rgb(235, 80, 80),
    egui::Color32::from_rgb(90, 200, 90),
    egui::Color32::from_rgb(80, 140, 245),
];

/// Distance from a point to the line piece a-b.
fn distance_to_piece(p: egui::Pos2, a: egui::Pos2, b: egui::Pos2) -> f32 {
    let ab = b - a;
    let t = if ab.length_sq() > 0.0 { ((p - a).dot(ab) / ab.length_sq()).clamp(0.0, 1.0) } else { 0.0 };
    (a + ab * t).distance(p)
}

/// How far a prop's position setting changes along an axis for a mouse
/// move of `delta`, when one unit of the setting moves it `per_unit` on
/// screen. Nothing for an axis that points straight at the camera.
fn along_axis(delta: Vec2, per_unit: Vec2) -> f32 {
    let len = per_unit.length_sq();
    if len < 4.0 { 0.0 } else { delta.dot(per_unit) / len }
}

/// The turn (radians) for a mouse move from `from` to `to` around `center`,
/// about an axis that points toward the camera (+) or away from it (-).
fn turn_around(center: egui::Pos2, from: egui::Pos2, to: egui::Pos2, toward: f32) -> f32 {
    let (a, b) = (from - center, to - center);
    if a.length_sq() < 1.0 || b.length_sq() < 1.0 {
        return 0.0;
    }
    // Screen y runs downward: counterclockwise as seen is negative here.
    let angle = (a.x * b.y - a.y * b.x).atan2(a.dot(b));
    if toward >= 0.0 { -angle } else { angle }
}

/// The selected prop's handles over the output preview: arrows to move it
/// along each axis, circles to turn it, and (while attaching) the spots it
/// can be attached to. Returns whether the mouse is theirs this frame.
fn prop_handles(
    ui: &mut Ui,
    image: egui::Rect,
    response: &egui::Response,
    settings: &mut Settings,
    state: &mut PanelState,
    info: &PanelInfo,
) -> bool {
    if settings.scene.locked {
        state.attaching = None;
        return false;
    }
    let g = &info.gizmo;
    let Some(id) = g.id.filter(|id| state.selected_prop == Some(*id) && state.section == Section::Props) else {
        state.attaching = None;
        if matches!(state.dragging, Some(Dragging::Axis(..) | Dragging::Ring(..))) {
            state.dragging = None;
        }
        return false;
    };
    let at = |uv: [f32; 2]| image.min + Vec2::new(uv[0] * image.width(), uv[1] * image.height());
    let scale = |uv: [f32; 2]| Vec2::new(uv[0] * image.width(), uv[1] * image.height());
    let origin = at(g.origin);
    let painter = ui.painter().with_clip_rect(image);
    let mouse = response.hover_pos().or_else(|| response.interact_pointer_pos());

    // Attaching: spots to click.
    if state.attaching == Some(id) {
        let mut chosen = None;
        let font = egui::FontId::proportional(12.0);
        let scene_spot = egui::Rect::from_min_size(image.min + Vec2::splat(10.0), Vec2::new(150.0, 26.0));
        let over_scene = mouse.is_some_and(|m| scene_spot.contains(m));
        painter.rect_filled(scene_spot, 6.0, if over_scene { egui::Color32::from_rgb(70, 110, 220) } else { egui::Color32::from_black_alpha(170) });
        painter.text(scene_spot.center(), egui::Align2::CENTER_CENTER, "Scene (not attached)", font.clone(), egui::Color32::WHITE);
        if over_scene {
            chosen = Some(AttachTarget::Scene);
        }
        let nearest = mouse
            .and_then(|m| {
                g.spots
                    .iter()
                    .map(|s| (at(s.at).distance(m), s))
                    .min_by(|a, b| a.0.total_cmp(&b.0))
            })
            .filter(|(d, _)| *d < 22.0 && !over_scene)
            .map(|(_, s)| s);
        for spot in &g.spots {
            let p = at(spot.at);
            let hot = nearest.is_some_and(|n| n == spot);
            let color = match spot.target {
                AttachTarget::Prop(_) => egui::Color32::from_rgb(245, 180, 60),
                _ => egui::Color32::from_rgb(90, 170, 255),
            };
            painter.circle_filled(p, if hot { 9.0 } else { 6.0 }, color);
            painter.circle_stroke(p, if hot { 9.0 } else { 6.0 }, egui::Stroke::new(1.5_f32, egui::Color32::WHITE));
            // Every spot is named; the one under the mouse stands out.
            let name = match &spot.target {
                AttachTarget::Bone(bone) => pretty_bone(bone),
                _ => spot.name.clone(),
            };
            let size = if hot { 13.0 } else { 10.5 };
            let text = painter.layout_no_wrap(name, egui::FontId::proportional(size), egui::Color32::WHITE);
            let pos = p + Vec2::new(12.0, -text.size().y / 2.0);
            let back = egui::Color32::from_black_alpha(if hot { 220 } else { 120 });
            painter.rect_filled(egui::Rect::from_min_size(pos, text.size()).expand(3.0), 4.0, back);
            painter.galley(pos, text, egui::Color32::WHITE);
            if hot {
                chosen = Some(spot.target.clone());
            }
        }
        if response.clicked() {
            match chosen {
                Some(to) => state.attach_picked = Some((id, to)),
                None => state.attaching = None,
            }
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            state.attaching = None;
        }
        return true;
    }

    // The handles: circles to turn, arrows to move.
    let rings: [Vec<egui::Pos2>; 3] = std::array::from_fn(|i| g.rings[i].iter().map(|p| at(*p)).collect());
    let tips: [egui::Pos2; 3] = std::array::from_fn(|i| at(g.tips[i]));
    let mut over = None;
    if state.dragging.is_none()
        && let Some(m) = mouse
    {
        for (i, tip) in tips.iter().enumerate() {
            if tip.distance(m) < 11.0 || distance_to_piece(m, origin + (*tip - origin) * 0.25, *tip) < 5.0 {
                over = Some(Dragging::Axis(id, i));
            }
        }
        if over.is_none() {
            let ring = (0..3)
                .filter_map(|i| {
                    rings[i]
                        .windows(2)
                        .map(|w| distance_to_piece(m, w[0], w[1]))
                        .min_by(f32::total_cmp)
                        .map(|d| (d, i))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .filter(|(d, _)| *d < 6.0);
            over = ring.map(|(_, i)| Dragging::Ring(id, i));
        }
    }
    let active = match state.dragging {
        Some(d @ (Dragging::Axis(..) | Dragging::Ring(..))) => Some(d),
        _ => over,
    };
    for i in 0..3 {
        let hot = active == Some(Dragging::Ring(id, i));
        let stroke = egui::Stroke::new(if hot { 3.0_f32 } else { 1.5 }, AXIS_COLORS[i].gamma_multiply(if hot { 1.0 } else { 0.75 }));
        painter.add(egui::Shape::line(rings[i].clone(), stroke));
    }
    for i in 0..3 {
        let hot = active == Some(Dragging::Axis(id, i));
        let dir = tips[i] - origin;
        if dir.length() < 6.0 {
            continue;
        }
        let stroke = egui::Stroke::new(if hot { 4.0_f32 } else { 2.5 }, AXIS_COLORS[i]);
        painter.line_segment([origin, tips[i]], stroke);
        painter.circle_filled(tips[i], if hot { 7.0 } else { 5.0 }, AXIS_COLORS[i]);
        painter.text(
            tips[i] + dir.normalized() * 12.0,
            egui::Align2::CENTER_CENTER,
            ["X", "Y", "Z"][i],
            egui::FontId::proportional(11.0),
            egui::Color32::WHITE,
        );
    }
    painter.circle_filled(origin, 3.5, egui::Color32::WHITE);

    if response.drag_started()
        && let Some(grabbed) = over
    {
        state.dragging = Some(grabbed);
    }
    let delta = response.drag_delta();
    let prop = settings.props.iter_mut().find(|p| p.id == id);
    match (state.dragging, prop) {
        (Some(Dragging::Axis(_, i)), Some(prop)) => {
            prop.position[i] += along_axis(delta, scale(g.per_unit[i]));
        }
        (Some(Dragging::Ring(_, i)), Some(prop)) => {
            if let Some(m) = response.interact_pointer_pos()
                && delta != Vec2::ZERO
            {
                rotate_prop(prop, i, turn_around(origin, m - delta, m, g.toward[i]));
            }
        }
        _ => {}
    }
    let ours = matches!(state.dragging, Some(Dragging::Axis(..) | Dragging::Ring(..)));
    if ours && !response.dragged() {
        state.dragging = None;
    }
    if ours || over.is_some() {
        ui.ctx().set_cursor_icon(if ours { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
        return true;
    }
    false
}

/// The camera by mouse, over the preview: the right button held turns it
/// round the avatar, the middle one (or Shift with the right) slides it,
/// and Shift with the wheel brings it nearer or farther. It writes the
/// scene's Framing, as the sliders do. Returns whether it has the mouse.
fn camera_by_mouse(ui: &mut Ui, image: egui::Rect, response: &egui::Response, settings: &mut Settings) -> bool {
    if settings.scene.camera_locked {
        return false;
    }
    let held_id = ui.id().with("camera_by_mouse");
    let (right, middle, shift, delta, scroll, at) = ui.input(|i| {
        (
            i.pointer.button_down(egui::PointerButton::Secondary),
            i.pointer.button_down(egui::PointerButton::Middle),
            i.modifiers.shift,
            i.pointer.delta(),
            i.smooth_scroll_delta,
            i.pointer.hover_pos(),
        )
    });
    // It starts over the picture, and then goes on wherever the mouse is.
    let was: bool = ui.data(|d| d.get_temp(held_id)).unwrap_or(false);
    let over = response.hovered() || at.is_some_and(|p| image.contains(p) && response.contains_pointer());
    let held = (right || middle) && (was || over);
    if held != was {
        ui.data_mut(|d| d.insert_temp(held_id, held));
    }
    let o = &mut settings.output;
    if held && delta != Vec2::ZERO {
        if middle || shift {
            // (As far as the picture moves at the avatar's distance.)
            let per_point = 2.0 * o.camera_distance.max(0.1) * (o.camera_fov.to_radians() / 2.0).tan() / image.height().max(1.0);
            o.camera_side = (o.camera_side - delta.x * per_point).clamp(-2.0, 2.0);
            o.camera_height = (o.camera_height + delta.y * per_point).clamp(0.0, 2.5);
        } else {
            let mut yaw = o.camera_yaw - delta.x * 0.4;
            if yaw > 180.0 {
                yaw -= 360.0;
            } else if yaw < -180.0 {
                yaw += 360.0;
            }
            o.camera_yaw = yaw;
            o.camera_pitch = (o.camera_pitch + delta.y * 0.3).clamp(-60.0, 60.0);
        }
    }
    // (Shift turns the wheel sideways on some systems.)
    let wheel = if scroll.y != 0.0 { scroll.y } else { scroll.x };
    let zoomed = over && shift && wheel != 0.0;
    if zoomed {
        o.camera_distance = (o.camera_distance * (1.0 - wheel * 0.002)).clamp(0.3, 6.0);
    }
    if held {
        ui.ctx().set_cursor_icon(if middle || shift { egui::CursorIcon::Move } else { egui::CursorIcon::Grabbing });
    }
    held || zoomed
}

/// Moves or resizes the avatar by dragging or scrolling over the preview.
/// Dragging in the output preview moves the prop under the mouse, or else
/// the avatar (unless its position is locked). Scrolling resizes whichever
/// is under the mouse; clicking a prop opens it in Props.
fn drag_preview(
    ui: &mut Ui,
    image: egui::Rect,
    settings: &mut Settings,
    state: &mut PanelState,
    info: &PanelInfo,
) {
    let response = ui.interact(image, ui.id().with("drag_preview"), Sense::click_and_drag());
    if camera_by_mouse(ui, image, &response, settings) {
        return;
    }
    if prop_handles(ui, image, &response, settings, state, info) {
        return;
    }
    // Ask what's under the mouse (not mid-drag, so the target stays put).
    if let Some(p) = response.hover_pos()
        && state.dragging.is_none()
    {
        state.hover_request = Some([
            (p.x - image.left()) / image.width().max(1.0),
            (p.y - image.top()) / image.height().max(1.0),
        ]);
    }
    let hovered = info
        .prop_hover
        .filter(|h| settings.props.iter().any(|p| p.id == h.id && p.visible));
    let locked = settings.avatar.locked;
    let scene_locked = settings.scene.locked;
    if response.drag_started() {
        state.dragging = match hovered {
            Some(h) => {
                state.selected_prop = Some(h.id);
                (!scene_locked).then_some(Dragging::Prop(h))
            }
            None if !locked => Some(Dragging::Avatar),
            None => None,
        };
    }
    let fov = (settings.output.camera_fov.to_radians() / 2.0).tan();
    let delta = response.drag_delta();
    match state.dragging {
        Some(Dragging::Avatar) if delta != Vec2::ZERO => {
            let o = &settings.output;
            // Meters per point at the avatar's distance from the camera.
            let depth = (o.camera_distance - settings.avatar.position[2]).max(0.1);
            let per_point = 2.0 * depth * fov / image.height().max(1.0);
            let p = &mut settings.avatar.position;
            p[0] += delta.x * per_point;
            p[1] -= delta.y * per_point;
        }
        Some(Dragging::Axis(..) | Dragging::Ring(..)) => {}
        Some(Dragging::Prop(h)) if delta != Vec2::ZERO => {
            let per_point = 2.0 * h.depth * fov / image.height().max(1.0);
            let (dx, dy) = (delta.x * per_point, -delta.y * per_point);
            if let Some(prop) = settings.props.iter_mut().find(|p| p.id == h.id) {
                for i in 0..3 {
                    prop.position[i] += h.right[i] * dx + h.up[i] * dy;
                }
            }
        }
        _ => {}
    }
    if !response.dragged() {
        state.dragging = None;
    }
    if response.clicked()
        && let Some(h) = hovered
    {
        state.selected_prop = Some(h.id);
        state.section = Section::Props;
    }
    if response.hovered() {
        // Plain scroll resizes; Ctrl + scroll is the interface zoom.
        let (scroll, ctrl) = ui.input(|i| (i.smooth_scroll_delta.y, i.modifiers.command));
        if scroll != 0.0 && !ctrl {
            let factor = 1.0 + scroll * 0.002;
            if let Some(h) = hovered {
                if !scene_locked
                    && let Some(prop) = settings.props.iter_mut().find(|p| p.id == h.id)
                {
                    prop.scale = (prop.scale * factor).clamp(PROP_SCALE.0, PROP_SCALE.1);
                }
            } else if !locked {
                let s = &mut settings.avatar.scale;
                *s = (*s * factor).clamp(0.2, 3.0);
            }
        }
    }
    let movable = if hovered.is_some() { !scene_locked } else { !locked };
    let cursor = if state.dragging.is_some() {
        egui::CursorIcon::Grabbing
    } else if movable {
        egui::CursorIcon::Grab
    } else {
        egui::CursorIcon::Default
    };
    let response = response.on_hover_cursor(cursor);
    if let Some(h) = hovered
        && state.dragging.is_none()
    {
        let name = settings
            .props
            .iter()
            .find(|p| p.id == h.id)
            .map_or("Prop", |p| p.name.as_str());
        response.on_hover_text(if scene_locked {
            format!("{name}: scene locked · click to select")
        } else {
            format!("{name}: drag to move · scroll to resize · click to edit")
        });
    } else if locked && state.dragging.is_none() {
        response.on_hover_text(if scene_locked {
            "Avatar and scene locked"
        } else {
            "Avatar position locked (props can still be moved)"
        });
    }
}

fn output_card(
    ui: &mut Ui,
    l: &Look,
    settings: &mut Settings,
    state: &mut PanelState,
    info: &PanelInfo,
) {
    let frame = theme::card(l);
    let inner = frame.show(ui, |ui| {
        ui.set_min_size(ui.available_size());
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("OUTPUT")
                    .font(bold(l.text_size * 0.78))
                    .color(l.text_dim),
            );
            ui.label(
                RichText::new(format!(
                    "{} × {} · {:.0} fps",
                    settings.output.width, settings.output.height, info.output_fps
                ))
                .color(l.text_faint)
                .small(),
            );
            if let Some(why) = &info.avatar_failed {
                ui.label(RichText::new("This avatar couldn't be read: pick another in Avatar & pose").color(l.warn).small())
                    .on_hover_text(why.as_str());
            } else if info.avatar_loading {
                ui.label(RichText::new("Loading avatar…").color(l.accent).small());
                ui.ctx().request_repaint();
            } else if let Some((waiting, total)) = info.props_loading {
                ui.label(
                    RichText::new(format!("Loading props: {} of {total}", total - waiting))
                        .color(l.accent)
                        .small(),
                )
                .on_hover_text("The avatar and props appear together once everything has loaded");
                ui.ctx().request_repaint();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(6.0);
                lock_toggle(ui, l, Locks::Camera, &mut settings.scene.camera_locked);
                ui.add_space(6.0);
                lock_toggle(ui, l, Locks::Scene, &mut settings.scene.locked);
                ui.add_space(6.0);
                lock_toggle(ui, l, Locks::Avatar, &mut settings.avatar.locked);
            });
        });
        ui.add_space(4.0);
        let area = ui.available_rect_before_wrap();
        // Background color behind the image, so letterboxing matches it.
        ui.painter().rect_filled(
            fit(area, info.output.map_or(area.size(), |(_, s)| s)),
            radius(l.control_radius),
            // (A see-through output shows over a neutral grey here.)
            if settings.output.transparent {
                egui::Color32::from_gray(48)
            } else {
                theme::rgb(settings.output.background)
            },
        );
        output_image(ui, area, info, radius(l.control_radius));
        let image = fit(area, info.output.map_or(area.size(), |(_, s)| s));
        drag_preview(ui, image, settings, state, info);
        shortcuts_legend(ui, l, area, settings);
        ui.allocate_rect(area, Sense::hover());
    });
    theme::paint_rim(ui.painter(), inner.response.rect, l);
}

/// Only the output, filling the window. Letterbox bars use the background
/// color, so a chroma key in OBS removes them too.
fn clean_output(ctx: &Context, l: &Look, settings: &mut Settings, state: &mut PanelState, info: &PanelInfo) {
    let background = theme::rgb(settings.output.background);
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(background))
        .show(ctx, |ui| {
            let area = ui.max_rect();
            output_image(ui, area, info, egui::CornerRadius::ZERO);
            show_controls_button(ui, l, area, settings, state);
        });
}

/// Seconds the "show controls" button stays after the mouse last moved.
const CONTROLS_BUTTON_STAYS: f32 = 2.5;

/// How visible the "show controls" button is (0 to 1), for the time since
/// the mouse last moved over the window: there while it moves, then fading
/// out, so it isn't in what OBS captures.
fn controls_button_alpha(since_moved: f32, mouse_inside: bool) -> f32 {
    if !mouse_inside {
        return 0.0;
    }
    ((CONTROLS_BUTTON_STAYS - since_moved) / 0.5).clamp(0.0, 1.0)
}

/// While only the output shows: a small button that brings the controls
/// back (like F1). Drag it to move it; it remembers where it was put.
fn show_controls_button(ui: &mut Ui, l: &Look, area: egui::Rect, settings: &mut Settings, state: &mut PanelState) {
    let (since_moved, mouse) = ui.input(|i| (i.pointer.time_since_last_movement(), i.pointer.latest_pos()));
    let dragging = ui.ctx().is_being_dragged(ui.id().with("show_controls"));
    let alpha = if dragging {
        1.0
    } else {
        controls_button_alpha(since_moved, mouse.is_some_and(|p| area.contains(p)))
    };
    if alpha <= 0.0 {
        return;
    }
    let text = "Show controls";
    let font = egui::FontId::proportional(l.text_size * 0.9);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, l.text);
    let size = galley.size() + Vec2::new(22.0, 12.0);
    // Its place is kept as a share of the window, so it stays put when the
    // window changes size; always wholly inside.
    let [fx, fy] = settings.output.controls_button;
    let room = (area.size() - size).max(Vec2::ZERO);
    let at = area.min + Vec2::new(fx.clamp(0.0, 1.0) * room.x, fy.clamp(0.0, 1.0) * room.y);
    let rect = egui::Rect::from_min_size(at, size);
    let response = ui
        .interact(rect, ui.id().with("show_controls"), Sense::click_and_drag())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Click to show the controls (or press F1). Drag to move this button.");
    if response.dragged() {
        let moved = at + response.drag_delta() - area.min;
        settings.output.controls_button = [
            if room.x > 0.0 { (moved.x / room.x).clamp(0.0, 1.0) } else { fx },
            if room.y > 0.0 { (moved.y / room.y).clamp(0.0, 1.0) } else { fy },
        ];
    }
    if response.clicked() {
        state.clean = false;
    }
    let strength = alpha * if response.hovered() || dragging { 1.0 } else { 0.9 };
    let painter = ui.painter();
    painter.rect_filled(rect, size.y / 2.0, with_alpha(egui::Color32::BLACK, 0.72 * strength));
    painter.rect_stroke(
        rect,
        size.y / 2.0,
        egui::Stroke::new(1.0_f32, with_alpha(egui::Color32::WHITE, 0.35 * strength)),
        egui::StrokeKind::Inside,
    );
    painter.galley_with_override_text_color(
        rect.center() - galley.size() / 2.0,
        galley,
        with_alpha(egui::Color32::WHITE, strength),
    );
}

fn top_bar(
    ui: &mut Ui,
    l: &Look,
    settings: &mut Settings,
    state: &mut PanelState,
    info: &PanelInfo,
) {
    ui.horizontal(|ui| {
        // Wordmark: the icon (the mask) and the name.
        let h = l.text_size * 1.9;
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(h), Sense::hover());
        match info.logo {
            Some(logo) => {
                ui.painter().image(
                    logo,
                    rect,
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    egui::Color32::WHITE,
                );
            }
            None => {
                ui.painter().circle_filled(rect.center(), h * 0.3, l.accent);
            }
        }
        ui.label(
            RichText::new("snapera")
                .font(bold(l.text_size * 1.35))
                .color(l.text),
        );
        ui.add_space(4.0);
        ui.label(RichText::new("live").color(l.text_faint));
        if !info.version.is_empty() {
            ui.label(RichText::new(short_version(info.version)).color(l.text_faint));
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            // Where the output goes: the Snapera Camera, or this window
            // (captured in OBS, which is lighter: no frames are copied).
            let to = settings.output.output_to();
            let hide = if to == OutputTo::Window {
                primary_button(ui, l, "Show only the output (F1)")
            } else {
                button(ui, l, "Hide controls (F1)")
            };
            if hide
                .on_hover_text(
                    "Shows only the output, filling the window, for capturing in OBS. The Snapera Camera \
                     turns off meanwhile. Press F1 to come back.",
                )
                .clicked()
            {
                state.clean = true;
            }
            let mut target = to;
            segmented(
                ui,
                l,
                &mut target,
                &[
                    (OutputTo::Camera, "Snapera Camera"),
                    (OutputTo::Window, "OBS window"),
                    (OutputTo::Spout, "Spout"),
                ],
            )
            .on_hover_text(
                "One at a time.\n\
                 Snapera Camera: apps pick it like a webcam (Discord, Zoom, OBS).\n\
                 OBS window: the window shows only the output, to capture in OBS (Window Capture). F1, or the \
                 small button that shows when you move the mouse, brings the controls back. It's the lightest \
                 way: no frames are copied off the graphics card.\n\
                 Spout: OBS shows the output with a Spout2 Capture source (needs the Spout2 plugin for OBS), \
                 with a transparent background. Works with any upscaler.",
            );
            if target != to {
                settings.output.send_to(target);
                // Choosing the OBS window shows it: only the output, with a
                // small button (or F1) to bring the controls back.
                if target == OutputTo::Window {
                    state.clean = true;
                }
            }
            ui.label(RichText::new("Output to").color(l.text_dim));
            ui.add_space(6.0);
            // Raw camera: the output is the webcam's own picture, and the
            // avatar and its scene aren't drawn at all while it's on.
            let tip = "Sends your webcam's own picture to the output instead of the avatar: the Snapera Camera, \
                       the OBS window and Spout all show it, and the avatar and scene aren't drawn meanwhile. \
                       It's always off when the app starts.";
            toggle(ui, l, &mut settings.output.raw_camera).on_hover_text(tip);
            let color = if settings.output.raw_camera { l.accent } else { l.text_dim };
            ui.label(RichText::new("Raw camera").color(color)).on_hover_text(tip);
            ui.add_space(10.0);
            ui.add_space(6.0);
            // Fixed widths: the numbers change every second, the layout doesn't.
            chip_sized(
                ui,
                l,
                l.accent,
                &format!("Output {:.0} fps", info.output_fps),
                &["Output 888 fps"],
            );
            let (dot, text) = if !settings.tracking.enabled {
                (l.text_faint, "Tracking off".to_owned())
            } else if info.tracking {
                (l.good, format!("Face {:.0} fps", info.tracking_fps))
            } else {
                (l.warn, "No face".to_owned())
            };
            chip_sized(ui, l, dot, &text, &["Face 888 fps", "Tracking off"]);
            let (dot, text) = if settings.camera.off {
                (l.text_faint, "Camera off".to_owned())
            } else if info.camera_fps > 0.5 {
                (l.good, format!("Camera {:.0} fps", info.camera_fps))
            } else {
                (l.warn, "No camera".to_owned())
            };
            chip_sized(ui, l, dot, &text, &["Camera 888 fps"]);
            // Only while voice lip sync is on.
            if settings.voice.enabled {
                let (dot, text) = if !info.mic.listening {
                    (l.warn, "No mic")
                } else if info.mic.level > 0.0 {
                    (l.good, "Voice")
                } else {
                    (l.text_faint, "Voice")
                };
                chip_sized(ui, l, dot, text, &["No mic"]);
            }
            ui.add_space(12.0);
            ui.label(RichText::new("Face cutouts").color(l.text_dim));
            toggle(ui, l, &mut settings.cutouts.enabled)
                .on_hover_text("Show your real eyes and mouth on the avatar. Turns voice lip sync off.");
            ui.add_space(12.0);
            ui.label(RichText::new("Voice").color(l.text_dim));
            toggle(ui, l, &mut settings.voice.enabled)
                .on_hover_text("Voice lip sync: the mouth follows your voice through the microphone. Off, Snapera doesn't listen to the microphone at all.");
        });
    });
}

fn nav(ui: &mut Ui, l: &Look, settings: &mut Settings, state: &mut PanelState) {
    let h = (l.text_size * 2.5 * l.density.max(0.8)).round();
    ui.add_space(4.0);
    for (section, label) in Section::ALL {
        let w = ui.available_width();
        let (rect, response) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
        if response.clicked() {
            state.section = section;
        }
        let selected = state.section == section;
        let painter = ui.painter();
        let r = radius(l.control_radius.max(6.0));
        if selected {
            painter.rect_filled(rect, r, l.glass_strong);
            painter.rect_stroke(
                rect,
                r,
                egui::Stroke::new(1.0_f32, l.edge),
                egui::StrokeKind::Inside,
            );
            // Accent bar on the left edge.
            let bar = egui::Rect::from_min_size(
                egui::pos2(rect.left() + 5.0, rect.center().y - h * 0.2),
                Vec2::new(3.0, h * 0.4),
            );
            painter.rect_filled(bar, egui::CornerRadius::same(2), l.accent);
        } else if response.hovered() {
            painter.rect_filled(rect, r, l.control);
        }
        let color = if selected { l.text } else { l.text_dim };
        let icon_size = l.text_size * 1.15;
        paint_icon(
            painter,
            section,
            egui::pos2(rect.left() + 16.0 + icon_size / 2.0, rect.center().y),
            icon_size,
            if selected { l.accent } else { l.text_faint },
        );
        painter.text(
            egui::pos2(rect.left() + 22.0 + icon_size * 1.2, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            if selected {
                bold(l.text_size)
            } else {
                egui::FontId::proportional(l.text_size)
            },
            color,
        );
        ui.add_space(2.0);
    }

    // Light/dark switch at the bottom of the rail.
    ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
        ui.add_space(4.0);
        segmented(
            ui,
            l,
            &mut settings.theme.mode,
            &[(ThemeMode::Dark, "Dark"), (ThemeMode::Light, "Light")],
        );
    });
}

/// Small line icons for the navigation rail.
fn paint_icon(
    painter: &egui::Painter,
    section: Section,
    c: egui::Pos2,
    size: f32,
    color: egui::Color32,
) {
    use egui::{Shape, Stroke, pos2, vec2};
    let s = size / 2.0;
    let stroke = Stroke::new(1.5_f32, color);
    let p = |x: f32, y: f32| c + vec2(x * s, y * s);
    let arc = |center: egui::Pos2, r: f32, from: f32, to: f32| {
        let steps = 16;
        (0..=steps)
            .map(|i| {
                let a = from + (to - from) * i as f32 / steps as f32;
                center + vec2(a.cos() * r, a.sin() * r)
            })
            .collect::<Vec<_>>()
    };
    use std::f32::consts::PI;
    match section {
        Section::Avatar => {
            painter.circle_stroke(p(0.0, -0.35), s * 0.38, stroke);
            painter.add(Shape::line(
                arc(p(0.0, 0.95), s * 0.8, PI, 2.0 * PI),
                stroke,
            ));
        }
        Section::Props => {
            let top = [p(0.0, -0.85), p(0.8, -0.4), p(0.0, 0.05), p(-0.8, -0.4)];
            painter.add(Shape::closed_line(top.to_vec(), stroke));
            painter.line_segment([p(-0.8, -0.4), p(-0.8, 0.45)], stroke);
            painter.line_segment([p(0.8, -0.4), p(0.8, 0.45)], stroke);
            painter.line_segment([p(0.0, 0.05), p(0.0, 0.9)], stroke);
            painter.line_segment([p(-0.8, 0.45), p(0.0, 0.9)], stroke);
            painter.line_segment([p(0.8, 0.45), p(0.0, 0.9)], stroke);
        }
        Section::Cutouts => {
            // An eye: two arcs and a pupil.
            painter.add(Shape::line(
                arc(p(0.0, 0.9), s * 1.25, -0.78 * PI, -0.22 * PI),
                stroke,
            ));
            painter.add(Shape::line(
                arc(p(0.0, -0.9), s * 1.25, 0.22 * PI, 0.78 * PI),
                stroke,
            ));
            painter.circle_filled(c, s * 0.28, color);
        }
        Section::Tracking => {
            for (a, b) in [
                ((-1.0, -0.45), (-1.0, -1.0)),
                ((1.0, -0.45), (1.0, -1.0)),
                ((-1.0, 0.45), (-1.0, 1.0)),
                ((1.0, 0.45), (1.0, 1.0)),
            ] {
                painter.line_segment([p(a.0, a.1), p(b.0, b.1)], stroke);
            }
            for (a, b) in [
                ((-1.0, -1.0), (-0.45, -1.0)),
                ((1.0, -1.0), (0.45, -1.0)),
                ((-1.0, 1.0), (-0.45, 1.0)),
                ((1.0, 1.0), (0.45, 1.0)),
            ] {
                painter.line_segment([p(a.0, a.1), p(b.0, b.1)], stroke);
            }
            painter.circle_filled(p(-0.32, -0.2), s * 0.12, color);
            painter.circle_filled(p(0.32, -0.2), s * 0.12, color);
            painter.add(Shape::line(
                arc(p(0.0, 0.05), s * 0.4, 0.25 * PI, 0.75 * PI),
                stroke,
            ));
        }
        Section::Output => {
            let screen = egui::Rect::from_min_max(p(-0.95, -0.75), p(0.95, 0.45));
            painter.rect_stroke(
                screen,
                egui::CornerRadius::same(2),
                stroke,
                egui::StrokeKind::Middle,
            );
            painter.line_segment([p(0.0, 0.45), p(0.0, 0.85)], stroke);
            painter.line_segment([p(-0.45, 0.88), p(0.45, 0.88)], stroke);
        }
        Section::Vr => {
            // A headset: its box, and the two lenses.
            painter.rect_stroke(
                egui::Rect::from_min_max(p(-1.0, -0.55), p(1.0, 0.55)),
                radius(4.0),
                stroke,
                egui::StrokeKind::Middle,
            );
            painter.circle_stroke(p(-0.45, 0.0), s * 0.22, stroke);
            painter.circle_stroke(p(0.45, 0.0), s * 0.22, stroke);
        }
        Section::Browse => {
            // A magnifying glass.
            painter.circle_stroke(p(-0.15, -0.15), s * 0.55, stroke);
            painter.line_segment([p(0.25, 0.25), p(0.85, 0.85)], stroke);
        }
        Section::Triggers => {
            // A lightning bolt.
            painter.add(Shape::line(
                vec![p(0.35, -1.0), p(-0.5, 0.15), p(0.1, 0.15), p(-0.35, 1.0), p(0.55, -0.2), p(-0.05, -0.2), p(0.35, -1.0)],
                stroke,
            ));
        }
        Section::Settings => {
            painter.circle_stroke(c, s * 0.85, stroke);
            let mut half = arc(c, s * 0.85, -0.5 * PI, 0.5 * PI);
            half.push(c);
            painter.add(Shape::convex_polygon(half, color, Stroke::NONE));
        }
    }
    let _ = pos2;
}

// ---------------------------------------------------------------------------
// Create
// ---------------------------------------------------------------------------

/// The settings column's right edge: drag it to change the column's share
/// of the window (saved in the settings).
fn column_handle(
    ctx: &egui::Context,
    column: egui::Rect,
    window_width: f32,
    min_w: f32,
    max_w: f32,
    theme: &mut ThemeSettings,
) {
    let edge = egui::Rect::from_x_y_ranges(
        column.right() - 4.0..=column.right() + 4.0,
        column.top()..=column.bottom(),
    );
    egui::Area::new(egui::Id::new("settings-column-edge"))
        .order(egui::Order::Foreground)
        .fixed_pos(edge.min)
        .show(ctx, |ui| {
            let r = ui.allocate_rect(egui::Rect::from_min_size(edge.min, edge.size()), Sense::drag());
            if r.hovered() || r.dragged() {
                ctx.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            if r.dragged()
                && let Some(pointer) = r.interact_pointer_pos()
            {
                let w = (pointer.x - column.left()).clamp(min_w, max_w);
                let fraction = (w / window_width.max(1.0)).clamp(0.15, 0.7);
                if (fraction - theme.panel_fraction).abs() > 0.0005 {
                    theme.panel_fraction = fraction;
                }
            }
        });
}

/// Keyboard and mouse shortcuts, as a compact strip of key chips along the
/// bottom of the preview (wrapping on narrow windows). H or a click hides it.
fn shortcuts_legend(ui: &mut Ui, l: &Look, area: egui::Rect, settings: &mut Settings) {
    let painter = ui.painter_at(area);
    let font = egui::FontId::proportional(l.text_size * 0.76);
    let key_font = bold(l.text_size * 0.72);
    let h = (l.text_size * 1.55).round();
    let gap = 6.0;
    let margin = 10.0;

    if !settings.theme.show_shortcuts {
        let r = ui.put(
            egui::Rect::from_min_size(
                area.left_bottom() + Vec2::new(margin, -margin - h),
                Vec2::new(l.text_size * 7.5, h),
            ),
            egui::Button::new(RichText::new("Shortcuts (H)").font(font).color(l.text_dim))
                .fill(with_alpha(l.glass_strong, 0.9))
                .corner_radius(radius(h / 2.0)),
        );
        if r.clicked() {
            settings.theme.show_shortcuts = true;
        }
        return;
    }

    let mut keys: Vec<(&str, &str)> = vec![
        ("F1", "Hide controls"),
        ("Ctrl + Z", "Undo"),
        ("T", "Tracking"),
        ("C", "Recalibrate"),
        ("R", "Turn around"),
    ];
    keys.extend([("Drag", "Move"), ("Scroll", "Resize"), ("Click prop", "Edit it")]);
    if !settings.scene.camera_locked {
        keys.extend([("Right-drag", "Turn camera"), ("Middle-drag", "Slide camera"), ("Shift + scroll", "Camera distance")]);
    }
    keys.extend([("Ctrl + scroll", "UI size"), ("H", "Hide this")]);

    // Lay the chips out left to right, wrapping, then draw from the bottom up.
    let chips: Vec<_> = keys
        .iter()
        .map(|(key, what)| {
            let k = ui.fonts_mut(|f| f.layout_no_wrap((*key).to_owned(), key_font.clone(), l.text));
            let t = ui.fonts_mut(|f| f.layout_no_wrap((*what).to_owned(), font.clone(), l.text_dim));
            let w = k.size().x + t.size().x + 26.0;
            (k, t, w)
        })
        .collect();
    let max_w = (area.width() - margin * 2.0).max(60.0);
    let mut rows: Vec<Vec<usize>> = vec![Vec::new()];
    let mut x = 0.0;
    for (i, (_, _, w)) in chips.iter().enumerate() {
        if x > 0.0 && x + w > max_w {
            rows.push(Vec::new());
            x = 0.0;
        }
        if let Some(r) = rows.last_mut() {
            r.push(i);
        }
        x += w + gap;
    }
    let mut bounds = egui::Rect::NOTHING;
    for (row_index, row) in rows.iter().enumerate() {
        let y = area.bottom() - margin - h - (rows.len() - 1 - row_index) as f32 * (h + gap);
        let mut x = area.left() + margin;
        for &i in row {
            let (k, t, w) = &chips[i];
            let rect = egui::Rect::from_min_size(egui::pos2(x, y), Vec2::new(*w, h));
            bounds = bounds.union(rect);
            painter.rect(
                rect,
                radius(h / 2.0),
                with_alpha(l.glass_strong, 0.9),
                egui::Stroke::new(1.0_f32, l.edge),
                egui::StrokeKind::Inside,
            );
            let key = egui::Rect::from_min_size(
                egui::pos2(rect.left() + 4.0, rect.top() + 3.0),
                Vec2::new(k.size().x + 10.0, h - 6.0),
            );
            painter.rect_filled(key, radius((h - 6.0) / 2.0), l.control);
            painter.galley(
                egui::pos2(key.left() + 5.0, key.center().y - k.size().y / 2.0),
                k.clone(),
                l.text,
            );
            painter.galley(
                egui::pos2(key.right() + 6.0, rect.center().y - t.size().y / 2.0),
                t.clone(),
                l.text_dim,
            );
            x += w + gap;
        }
    }
    if ui
        .interact(bounds, ui.id().with("shortcuts"), Sense::click())
        .on_hover_text("Click or press H to hide")
        .clicked()
    {
        settings.theme.show_shortcuts = false;
    }
}

/// The current scene: its name, saving it, and the saved scenes.
fn scene_card(
    ui: &mut Ui,
    l: &Look,
    settings: &mut Settings,
    state: &mut PanelState,
    info: &PanelInfo,
    actions: &mut Vec<Action>,
) {
    let mut header = Vec::new();
    let mut new_clicked = false;
    let mut import_clicked = false;
    let replaces_unsaved = info.scene_dirty;
    card(
        ui,
        l,
        "Scene",
        |ui| {
            if info.scene_dirty {
                chip(ui, l, l.warn, "Unsaved changes");
            }
            if button(ui, l, "Import")
                .on_hover_text("Bring a scene over from another avatar")
                .clicked()
            {
                import_clicked = true;
            }
            if button(ui, l, "New scene").clicked() {
                new_clicked = true;
            }
        },
        |ui| {
            let title = if settings.scene.name.is_empty() {
                "Untitled scene".to_owned()
            } else {
                settings.scene.name.clone()
            };
            let count = settings.props.len();
            ui.horizontal(|ui| {
                ui.label(RichText::new(title).color(l.text).strong());
                ui.label(
                    RichText::new(if count == 1 { "1 prop".to_owned() } else { format!("{count} props") })
                        .color(l.text_faint)
                        .small(),
                );
            });
            if let Some(draft) = &mut state.new_scene {
                new_scene_picker(ui, l, draft, replaces_unsaved, &mut header);
                if header.iter().any(|a| matches!(a, Action::NewScene(_))) || state_close(&header) {
                    state.new_scene = None;
                }
                return;
            }
            if let Some(with_pose) = &mut state.import_scene {
                import_scene_list(ui, l, with_pose, replaces_unsaved, info, &mut state.confirm_scene, &mut header);
            }
            ui.label(
                RichText::new(
                    "A scene is your props and where they are, where this avatar stands, and its pose. Each \
                     avatar has its own scenes; Import brings one over from another avatar (attached props \
                     go to the same body part).",
                )
                .color(l.text_faint)
                .small(),
            );
            if let Some(m) = &state.scene_message {
                ui.label(RichText::new(m).color(l.text_dim).small());
            }
            ui.horizontal(|ui| {
                if state.scene_name.is_empty() {
                    state.scene_name.clone_from(&settings.scene.name);
                }
                let w = (ui.available_width() - 120.0).max(80.0);
                ui.add(
                    egui::TextEdit::singleline(&mut state.scene_name)
                        .desired_width(w)
                        .hint_text("Scene name"),
                );
                let can = !state.scene_name.trim().is_empty();
                let save = ui.add_enabled_ui(can, |ui| primary_button(ui, l, "Save scene"));
                if save.inner.on_hover_text("Saves over a scene with the same name").clicked() {
                    header.push(Action::SaveScene(state.scene_name.trim().to_owned()));
                }
            });

            if !info.scene_files.is_empty() {
                ui.add_space(6.0);
                ui.label(RichText::new("SAVED SCENES").font(bold(l.text_size * 0.72)).color(l.text_dim));
            }
            for entry in info.scene_files {
                let current = entry.name == settings.scene.name;
                // Being renamed: a name box in place of the row.
                if let Some((file, name)) = &mut state.rename_scene
                    && *file == entry.file
                {
                    let mut done = false;
                    ui.horizontal(|ui| {
                        let w = (ui.available_width() - 170.0).max(80.0);
                        let edit = ui.add(egui::TextEdit::singleline(name).desired_width(w).hint_text("New name"));
                        if !edit.has_focus() && !edit.lost_focus() {
                            edit.request_focus();
                        }
                        let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        let can = !name.trim().is_empty();
                        let rename = ui.add_enabled_ui(can, |ui| primary_button(ui, l, "Rename")).inner;
                        if can && (rename.clicked() || enter) {
                            header.push(Action::RenameScene(file.clone(), name.trim().to_owned()));
                        }
                        if button(ui, l, "Cancel").clicked() {
                            done = true;
                        }
                    });
                    if done {
                        state.rename_scene = None;
                    }
                    continue;
                }
                let item = list_item(ui, l, &entry.name, if current { "Current scene" } else { "Click to load" }, current);
                let h = ui.spacing().interact_size.y;
                let rect = egui::Rect::from_min_size(
                    egui::pos2(item.rect.right() - 92.0, item.rect.center().y - h / 2.0),
                    Vec2::new(84.0, h),
                );
                let remove = ui.put(
                    rect,
                    egui::Button::new(RichText::new("Remove").small()).corner_radius(radius(l.control_radius)),
                );
                let rename = ui.put(
                    rect.translate(Vec2::new(-92.0, 0.0)),
                    egui::Button::new(RichText::new("Rename").small()).corner_radius(radius(l.control_radius)),
                );
                if rename.clicked() {
                    state.rename_scene = Some((entry.file.clone(), entry.name.clone()));
                    state.confirm_scene = None;
                } else if remove.clicked() {
                    state.confirm_scene = Some(Action::RemoveScene(entry.file.clone()));
                } else if item.clicked() {
                    if replaces_unsaved {
                        state.confirm_scene = Some(Action::LoadScene(entry.file.clone()));
                    } else {
                        header.push(Action::LoadScene(entry.file.clone()));
                    }
                }
            }

            // Confirmations.
            let question = match &state.confirm_scene {
                Some(Action::LoadScene(f)) => Some(format!(
                    "Load {}? The current scene's unsaved changes are lost.",
                    crate::library::scene_name(f)
                )),
                Some(Action::ImportScene { file, .. }) => Some(format!(
                    "Import {}? The current scene's unsaved changes are lost.",
                    crate::library::scene_name(file)
                )),
                Some(Action::RemoveScene(f)) => Some(format!(
                    "Remove the saved scene {}? The file goes to the Recycle Bin.",
                    crate::library::scene_name(f)
                )),
                _ => None,
            };
            if let Some(q) = question {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(q).color(l.warn));
                    if primary_button(ui, l, "Yes").clicked()
                        && let Some(a) = state.confirm_scene.take()
                    {
                        header.push(a);
                    }
                    if button(ui, l, "Cancel").clicked() {
                        state.confirm_scene = None;
                    }
                });
            }
        },
    );
    if import_clicked {
        state.import_scene = if state.import_scene.is_some() { None } else { Some(true) };
        state.new_scene = None;
        state.confirm_scene = None;
    }
    if new_clicked {
        state.import_scene = None;
        if state.new_scene.is_some() {
            state.new_scene = None;
        } else {
            state.confirm_scene = None;
            header.push(Action::OpenNewScene);
        }
    }
    header.retain(|a| *a != Action::CloseNewScene);
    actions.extend(header);
}

/// True when the picker asked to close without making a scene.
fn state_close(header: &[Action]) -> bool {
    header.contains(&Action::CloseNewScene)
}

/// "Import": scenes of other avatars, to copy into this avatar's.
fn import_scene_list(
    ui: &mut Ui,
    l: &Look,
    with_pose: &mut bool,
    replaces_unsaved: bool,
    info: &PanelInfo,
    confirm: &mut Option<Action>,
    header: &mut Vec<Action>,
) {
    ui.label(RichText::new("Import a scene").color(l.text).strong());
    if info.import_scenes.is_empty() {
        ui.label(
            RichText::new("No other avatar has saved scenes yet. Save a scene with another avatar, then import it here.")
                .color(l.text_dim)
                .small(),
        );
        ui.add_space(6.0);
        return;
    }
    ui.horizontal(|ui| {
        toggle(ui, l, with_pose);
        ui.label(RichText::new("Bring its pose too").color(l.text));
        ui.label(RichText::new("(off: this avatar keeps its pose)").color(l.text_faint).small());
    });
    for scene in info.import_scenes {
        let from = if scene.avatar.is_empty() {
            "Saved before scenes were per avatar · click to import".to_owned()
        } else {
            format!("From {} · click to import", scene.avatar)
        };
        if list_item(ui, l, &scene.name, &from, false).clicked() {
            let action = Action::ImportScene { file: scene.file.clone(), with_pose: *with_pose };
            if replaces_unsaved {
                *confirm = Some(action);
            } else {
                header.push(action);
            }
        }
    }
    ui.label(
        RichText::new("A copy is added to this avatar's scenes and loaded. The other avatar's scene isn't changed.")
            .color(l.text_faint)
            .small(),
    );
    ui.add_space(6.0);
}

/// Limbs hidden in this scene (the avatar file isn't changed).
fn body_parts_card(ui: &mut Ui, l: &Look, settings: &mut Settings) {
    card(ui, l, "Body parts in this scene", |_| {}, |ui| {
        ui.label(
            RichText::new("Hide limbs for this scene only. The avatar isn't changed; Snapera Create (coming soon) can remove them for good.")
                .color(l.text_faint)
                .small(),
        );
        egui::Grid::new("scene-limbs").num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
            for (i, (key, label, _)) in crate::settings::LIMBS.iter().enumerate() {
                let hidden = &mut settings.scene.hidden_limbs;
                let mut shown = !hidden.iter().any(|h| h == key);
                ui.horizontal(|ui| {
                    if toggle(ui, l, &mut shown).changed() {
                        if shown {
                            hidden.retain(|h| h != key);
                        } else {
                            hidden.push((*key).to_owned());
                        }
                    }
                    ui.label(RichText::new(*label).color(if shown { l.text } else { l.text_dim }));
                });
                if i % 2 == 1 {
                    ui.end_row();
                }
            }
        });
    });
}

/// "New scene": pick what to bring from other scenes. Nothing ticked makes
/// an empty scene with the avatar back in the middle.
fn new_scene_picker(ui: &mut Ui, l: &Look, draft: &mut NewSceneDraft, replaces_unsaved: bool, header: &mut Vec<Action>) {
    ui.label(RichText::new("New scene").color(l.text).strong());
    ui.label(
        RichText::new(
            "Starts empty, with your avatar back in the middle at normal size, facing the camera, in the \
             pose it has now. Tick what to bring from your other scenes: props (each where it is, shown or \
             hidden as it is), the avatar's position, the pose, hidden body parts. \"Everything\" ticks a \
             whole scene.",
        )
        .color(l.text_faint)
        .small(),
    );
    ui.add_space(4.0);
    if draft.sources.is_empty() {
        ui.label(RichText::new("No saved scenes to import from yet.").color(l.text_dim).small());
    }
    // Only one placement, pose and set of hidden body parts can be used, so
    // ticking one unticks it in the other scenes.
    let (mut avatar_from, mut pose_from, mut hidden_from) = (None, None, None);
    for (i, source) in draft.sources.iter_mut().enumerate() {
        let picked = source.ticked();
        let count = source.props.len();
        let what = match (count, picked) {
            (1, 0) => "1 prop".to_owned(),
            (n, 0) => format!("{n} props"),
            (_, p) => format!("{p} ticked"),
        };
        let detail = format!("{what} · click to {}", if source.open { "hide" } else { "choose" });
        let item = list_item(ui, l, &source.name, &detail, picked > 0);
        if item.clicked() {
            source.open = !source.open;
        }
        if !source.open {
            continue;
        }
        ui.indent(("new-scene-source", i), |ui| {
            ui.horizontal(|ui| {
                if ui
                    .small_button("Everything")
                    .on_hover_text("The whole scene: every prop where it is, shown or hidden as it is, the avatar's position, its pose and its hidden body parts")
                    .clicked()
                {
                    source.take_all(true);
                    (avatar_from, pose_from, hidden_from) = (
                        source.take_avatar.then_some(i).or(avatar_from),
                        source.take_pose.then_some(i).or(pose_from),
                        source.take_hidden.then_some(i).or(hidden_from),
                    );
                }
                if count > 1 && ui.small_button("All props").clicked() {
                    source.take.iter_mut().for_each(|t| *t = true);
                }
                if ui.small_button("None").clicked() {
                    source.take_all(false);
                }
            });
            match source.avatar {
                Some(_) => {
                    if ui
                        .checkbox(&mut source.take_avatar, "Avatar position, size and turn")
                        .changed()
                        && source.take_avatar
                    {
                        avatar_from = Some(i);
                    }
                }
                None => {
                    ui.label(
                        RichText::new("Avatar position: not saved in this scene (save it again to add it)")
                            .color(l.text_faint)
                            .small(),
                    );
                }
            }
            match source.pose {
                Some(_) => {
                    if ui.checkbox(&mut source.take_pose, "Pose").changed() && source.take_pose {
                        pose_from = Some(i);
                    }
                }
                None => {
                    ui.label(
                        RichText::new("Pose: not saved in this scene (save it again to add it)")
                            .color(l.text_faint)
                            .small(),
                    );
                }
            }
            if !source.hidden_limbs.is_empty() {
                let parts: Vec<String> = source.hidden_limbs.iter().map(|b| pretty_bone(b).to_lowercase()).collect();
                if ui
                    .checkbox(&mut source.take_hidden, format!("Hidden body parts ({})", parts.join(", ")))
                    .changed()
                    && source.take_hidden
                {
                    hidden_from = Some(i);
                }
            }
            for (p, take) in source.props.iter().zip(source.take.iter_mut()) {
                let kind = match p.mode {
                    PropMode::Attached => format!("on {}", pretty_bone(&p.bone).to_lowercase()),
                    PropMode::Static => "in the scene".to_owned(),
                    PropMode::OnProp => "on another prop".to_owned(),
                };
                let hidden = if p.visible { "" } else { ", hidden" };
                ui.checkbox(take, format!("{} ({kind}{hidden})", p.name))
                    .on_hover_text("Comes with its position, turn, size, what it's attached to, and whether it shows");
            }
        });
    }
    for (i, s) in draft.sources.iter_mut().enumerate() {
        if avatar_from.is_some_and(|keep| keep != i) {
            s.take_avatar = false;
        }
        if pose_from.is_some_and(|keep| keep != i) {
            s.take_pose = false;
        }
        if hidden_from.is_some_and(|keep| keep != i) {
            s.take_hidden = false;
        }
    }

    ui.add_space(6.0);
    if replaces_unsaved {
        ui.label(RichText::new("The current scene's unsaved changes are lost.").color(l.warn).small());
    }
    ui.horizontal(|ui| {
        let picked = draft.picked();
        let label = if picked.is_empty() {
            "Start empty scene".to_owned()
        } else {
            let n = picked.props.len();
            match n {
                0 => "Start scene".to_owned(),
                1 => "Start scene with 1 prop".to_owned(),
                _ => format!("Start scene with {n} props"),
            }
        };
        if primary_button(ui, l, &label).clicked() {
            header.push(Action::NewScene(picked));
        }
        if button(ui, l, "Cancel").clicked() {
            header.push(Action::CloseNewScene);
        }
    });
}

/// Every prop file: click one to add it to the scene, or remove the file.
fn prop_library_card(
    ui: &mut Ui,
    l: &Look,
    state: &mut PanelState,
    info: &PanelInfo,
    actions: &mut Vec<Action>,
) {
    let mut remove_file = None;
    let mut header = Vec::new();
    card(
        ui,
        l,
        "Prop library",
        |ui| {
            if button(ui, l, "Open folder").clicked() {
                header.push(Action::OpenAssetsFolder);
            }
            if button(ui, l, "Refresh").clicked() {
                header.push(Action::RefreshLibrary);
            }
        },
        |ui| {
            if info.prop_files.is_empty() {
                ui.label(
                    RichText::new("No prop files yet. \"+ Add prop\" copies one in.").color(l.text_faint),
                );
            }
            for entry in info.prop_files {
                let detail = format!("{} · {} KB · click to add to the scene", entry.file, entry.size_kb);
                let item = list_item(ui, l, &entry.name, &detail, false);
                let h = ui.spacing().interact_size.y;
                let button_rect = egui::Rect::from_min_size(
                    egui::pos2(item.rect.right() - 92.0, item.rect.center().y - h / 2.0),
                    Vec2::new(84.0, h),
                );
                let remove = ui.put(
                    button_rect,
                    egui::Button::new(RichText::new("Remove").small())
                        .corner_radius(radius(l.control_radius)),
                );
                if remove.clicked() {
                    state.confirm_remove_prop = Some(entry.file.clone());
                } else if item.clicked() {
                    actions.push(Action::AddPropFromLibrary(entry.file.clone()));
                }
                if state.confirm_remove_prop.as_deref() == Some(entry.file.as_str()) {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "Remove {}? The file goes to the Recycle Bin, and it leaves the scene.",
                                entry.name
                            ))
                            .color(l.warn),
                        );
                        if primary_button(ui, l, "Remove").clicked() {
                            remove_file = Some(entry.file.clone());
                            state.confirm_remove_prop = None;
                        }
                        if button(ui, l, "Cancel").clicked() {
                            state.confirm_remove_prop = None;
                        }
                    });
                }
            }
        },
    );
    actions.extend(header);
    if let Some(file) = remove_file {
        actions.push(Action::RemoveProp(file));
    }
}

/// Which files "+ Add" takes, and where to find them, under its card's title.
/// What avatars can be, in Live (it also takes rigged characters).
const AVATAR_FORMATS: &str = "VRM (.vrm), version 0.x or 1.0, or a character Snapera makes into one: rigged .glb, .fbx or .gltf with its files, an MMD model (.pmx), a Unity package (.unitypackage), or the .zip any of them came in";
const AVATAR_NOTE: &str = "VRoid Studio, VRoid Hub, Open Source Avatars and most VTuber avatar shops (BOOTH, Gumroad) offer VRM. \
A rigged .glb or .fbx character (Mixamo, Sketchfab, games) is made into a VRM when added: its bones and face shapes are found by their names. \
MMD models (.pmx) and Unity packages are made into one too; a package's Arktoon, lilToon or Poiyomi materials keep their toon shading. \
Blender files need exporting first (as .glb or .fbx).";

fn formats_note(ui: &mut Ui, l: &Look, formats: &str, note: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.label(RichText::new("Supported:").font(bold(l.text_size * 0.8)).color(l.text_dim));
        ui.label(RichText::new(formats).color(l.text_dim).small());
    });
    ui.label(RichText::new(note).color(l.text_faint).small());
    ui.add_space(4.0);
}

/// A horizontal level bar, 0 to 1.
fn meter(ui: &mut Ui, l: &Look, value: f32) {
    let h = (l.text_size * 0.75).round();
    let w = ui.available_width() - l.text_size * 3.5;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w.max(40.0), h), Sense::hover());
    let r = egui::CornerRadius::same((h / 2.0) as u8);
    ui.painter().rect_filled(rect, r, l.control_hover);
    let v = value.clamp(0.0, 1.0);
    if v > 0.0 {
        let fill = egui::Rect::from_min_size(rect.min, Vec2::new(rect.width() * v, h));
        ui.painter().rect_filled(fill, r, l.accent);
    }
    ui.label(
        RichText::new(format!("{:.0}%", v * 100.0))
            .color(l.text_dim)
            .small(),
    );
}

fn reset_link(ui: &mut Ui, l: &Look) -> bool {
    ui.add(
        egui::Label::new(RichText::new("Reset").color(l.text_faint).small()).sense(Sense::click()),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
    .clicked()
}

// ---------------------------------------------------------------------------
// Avatar
// ---------------------------------------------------------------------------

fn avatar_section(
    ui: &mut Ui,
    l: &Look,
    avatar: &mut AvatarSettings,
    state: &mut PanelState,
    info: &PanelInfo,
    actions: &mut Vec<Action>,
) {
    let mut remove_file = None;
    let mut edit_file = None;
    let mut renamed = None;
    let mut new_in_create = false;
    card(
        ui,
        l,
        "Library",
        |ui| {
            if button(ui, l, "Refresh").clicked() {
                actions.push(Action::RefreshLibrary);
            }
            if button(ui, l, "Open folder").clicked() {
                actions.push(Action::OpenAssetsFolder);
            }
            if primary_button(ui, l, "+ Add avatar").clicked() {
                actions.push(Action::AddAvatar);
            }
        },
        |ui| {
            formats_note(ui, l, AVATAR_FORMATS, AVATAR_NOTE);
            if let Some((good, note)) = info.library_notice {
                ui.label(RichText::new(note).color(if *good { l.good } else { l.warn }).small());
            }
            if let Some(m) = &state.link_message {
                ui.label(RichText::new(m).color(l.text_dim).small());
            }
            if info.avatars.is_empty() {
                ui.label(
                    RichText::new("No avatars yet. Add a .vrm file to get started.")
                        .color(l.text_faint),
                );
            }
            for entry in info.avatars {
                // Being renamed: a name box in place of the row.
                if let Some((file, name)) = &mut state.rename_avatar
                    && *file == entry.file
                {
                    let mut done = false;
                    ui.horizontal(|ui| {
                        let w = (ui.available_width() - 170.0).max(80.0);
                        let edit = ui.add(egui::TextEdit::singleline(name).desired_width(w).hint_text("New name"));
                        if !edit.has_focus() && !edit.lost_focus() {
                            edit.request_focus();
                        }
                        let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        let can = !name.trim().is_empty();
                        let rename = ui.add_enabled_ui(can, |ui| primary_button(ui, l, "Rename")).inner;
                        if can && (rename.clicked() || enter) {
                            renamed = Some((file.clone(), name.trim().to_owned()));
                        }
                        if button(ui, l, "Cancel").clicked() {
                            done = true;
                        }
                    });
                    if done {
                        state.rename_avatar = None;
                    }
                    continue;
                }
                let selected = avatar.file == entry.file;
                // (Short: the buttons take the rest of the row.)
                let detail = if selected {
                    format!("In use · {} KB", entry.size_kb)
                } else {
                    format!("{} KB", entry.size_kb)
                };
                let item = list_item(ui, l, &entry.name, &detail, selected);
                // Remove button inside the row, on the right.
                let h = ui.spacing().interact_size.y;
                let button_rect = egui::Rect::from_min_size(
                    egui::pos2(item.rect.right() - 92.0, item.rect.center().y - h / 2.0),
                    Vec2::new(84.0, h),
                );
                let remove = ui.put(
                    button_rect,
                    egui::Button::new(RichText::new("Remove").small())
                        .corner_radius(radius(l.control_radius)),
                );
                let edit_rect = egui::Rect::from_min_size(
                    egui::pos2(button_rect.left() - 204.0, button_rect.top()),
                    Vec2::new(196.0, h),
                );
                // (An avatar from VRoid Hub stays locked: not for Create.)
                let locked = crate::locked::is_locked(std::path::Path::new(&entry.file));
                let edit = ui
                    .add_enabled_ui(!locked, |ui| {
                        ui.put(
                            edit_rect,
                            egui::Button::new(RichText::new(if locked { "From VRoid Hub (locked)" } else { "Edit in Create (coming soon)" }).small())
                                .corner_radius(radius(l.control_radius)),
                        )
                    })
                    .inner
                    .on_disabled_hover_text("Avatars from VRoid Hub are kept locked inside Snapera, as VRoid Hub asks")
                    .on_hover_text(if info.create_running {
                        "Open it in Snapera Create, the avatar maker (coming soon)"
                    } else {
                        "Snapera Create, the avatar maker, is coming soon. If you have it, this starts it and opens the avatar there"
                    });
                let rename = ui
                    .put(
                        edit_rect.translate(Vec2::new(-92.0, 0.0)).with_max_x(edit_rect.left() - 8.0),
                        egui::Button::new(RichText::new("Rename").small()).corner_radius(radius(l.control_radius)),
                    )
                    .on_hover_text("Renames the avatar's file. Its saved scenes come along.");
                if rename.clicked() {
                    state.rename_avatar = Some((entry.file.clone(), entry.name.clone()));
                    state.confirm_remove = None;
                } else if remove.clicked() {
                    state.confirm_remove = Some(entry.file.clone());
                } else if edit.clicked() {
                    edit_file = Some(entry.file.clone());
                } else if item.clicked() && !selected {
                    avatar.file = entry.file.clone();
                }
                if state.confirm_remove.as_deref() == Some(entry.file.as_str()) {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "Remove {}? The file goes to the Recycle Bin.",
                                entry.name
                            ))
                            .color(l.warn),
                        );
                        if primary_button(ui, l, "Remove").clicked() {
                            remove_file = Some(entry.file.clone());
                            state.confirm_remove = None;
                        }
                        if button(ui, l, "Cancel").clicked() {
                            state.confirm_remove = None;
                        }
                    });
                }
            }
            ui.add_space(4.0);
            if button(ui, l, "+ New in Create (coming soon)")
                .on_hover_text("Snapera Create, the avatar maker, is coming soon. An avatar made there shows up here when it's saved.")
                .clicked()
            {
                new_in_create = true;
            }
        },
    );

    if new_in_create {
        actions.push(Action::NewInCreate);
    }
    if let Some(file) = remove_file {
        actions.push(Action::RemoveAvatar(file));
    }
    if let Some(file) = edit_file {
        actions.push(Action::EditInCreate(file));
    }
    if let Some((file, name)) = renamed {
        actions.push(Action::RenameAvatar(file, name));
    }

    card(ui, l, "Facing", |_| {}, |ui| {
        row(ui, l, "Face away fix", |ui| {
            toggle(ui, l, &mut avatar.flipped);
            ui.label(
                RichText::new("Turn 180° if the avatar shows its back")
                    .color(l.text_faint)
                    .small(),
            );
        });
        let mut reach = avatar.head_reach * 100.0;
        if slider_row(ui, l, "Head movement", &mut reach, 0.0..=100.0, "%", 0).changed() {
            avatar.head_reach = reach / 100.0;
        }
        ui.label(
            RichText::new("How much of your head's turn this avatar's head makes. Lower it for one whose head pokes through a helmet, a hood or a collar.")
                .color(l.text_faint)
                .small(),
        );
        let mut sway = avatar.sway * 100.0;
        if slider_row(ui, l, "Sway", &mut sway, 0.0..=200.0, "%", 0).changed() {
            avatar.sway = sway / 100.0;
        }
        ui.label(RichText::new("How much its hair, tails and cloth swing as you move, on avatars that have such parts. 0 holds them still; 100 is as the avatar was made.").color(l.text_faint).small());
        let mut shade = avatar.shade * 100.0;
        if slider_row(ui, l, "Shading", &mut shade, 0.0..=200.0, "%", 0).changed() {
            avatar.shade = shade / 100.0;
        }
        let mut edge = avatar.shade_edge * 100.0;
        if slider_row(ui, l, "Shade edge", &mut edge, 0.0..=200.0, "%", 0).changed() {
            avatar.shade_edge = edge / 100.0;
        }
        ui.label(
            RichText::new("Its toon shading: how dark the shaded side is (0 is lit flat), and how hard the line between light and shade is (0 a soft fade, 200 a cartoon line). 100 is as the avatar was made. For avatars with toon materials (VRM, and characters made into one with theirs kept); where the shade falls follows the scene's light.")
                .color(l.text_faint)
                .small(),
        );
        ui.label(
            RichText::new(
                "Where the avatar stands (position, size, turn) is part of the scene now: see Scene. \
                 Each avatar has its own scenes and pose.",
            )
            .color(l.text_faint)
            .small(),
        );
    });
    parts_card(ui, l, avatar);
}

/// The avatar's parts and its own menu's switches (see `parts`).
fn parts_card(ui: &mut Ui, l: &Look, avatar: &mut AvatarSettings) {
    let parts = crate::parts::current();
    if parts.file != avatar.file || (parts.parts.len() < 2 && parts.toggles.is_empty()) {
        return;
    }
    ui.add_space(10.0);
    let mut reset = false;
    let touched = !avatar.toggles.is_empty() || !avatar.parts.is_empty();
    card(
        ui,
        l,
        "Parts",
        |ui| {
            if touched {
                reset = button(ui, l, "As it came").on_hover_text("Every switch and part back to how the avatar came").clicked();
            }
        },
        |ui| {
            if !parts.toggles.is_empty() {
                ui.label(RichText::new("Its own switches, from the avatar's VRChat menu:").color(l.text_faint).small());
                let mut group = "";
                for toggle_of in &parts.toggles {
                    if toggle_of.group != group {
                        group = &toggle_of.group;
                        if !group.is_empty() {
                            let shown = group.split(" / ").map(crate::translate::shown).collect::<Vec<_>>().join(" / ");
                            ui.label(RichText::new(shown).color(l.text_dim).small());
                        }
                    }
                    let mut on = avatar.toggles.get(&toggle_of.name).copied().unwrap_or(toggle_of.starts_on);
                    ui.horizontal(|ui| {
                        if toggle(ui, l, &mut on).changed() {
                            avatar.toggles.insert(toggle_of.name.clone(), on);
                        }
                        ui.label(RichText::new(crate::translate::shown(&toggle_of.name)).color(l.text));
                    });
                }
                ui.add_space(6.0);
            }
            // What's shown now: as it came, as the switches leave it, as
            // set by hand.
            let (shown, _) = crate::parts::wanted(&parts, &avatar.toggles, &avatar.parts);
            ui.label(RichText::new("Each piece it's made of. Switch one off to hide it.").color(l.text_faint).small());
            for (name, _) in &parts.parts {
                let mut on = shown.get(name).copied().unwrap_or(true);
                ui.horizontal(|ui| {
                    if toggle(ui, l, &mut on).changed() {
                        avatar.parts.insert(name.clone(), on);
                    }
                    ui.label(RichText::new(crate::translate::shown(name)).color(l.text));
                });
            }
        },
    );
    if reset {
        avatar.toggles.clear();
        avatar.parts.clear();
    }
}

/// Where the avatar stands in this scene.
fn placement_card(ui: &mut Ui, l: &Look, avatar: &mut AvatarSettings) {
    let mut reset = false;
    let mut locked = avatar.locked;
    card(
        ui,
        l,
        "Avatar in this scene",
        |ui| {
            ui.add_enabled_ui(!locked, |ui| reset = reset_link(ui, l));
            ui.add_space(8.0);
            lock_toggle(ui, l, Locks::Avatar, &mut locked);
        },
        |ui| {
            ui.add_enabled_ui(!avatar.locked, |ui| {
                vec3_row(ui, l, "Position", &mut avatar.position, 0.005, " m", 2);
                slider_row(ui, l, "Size", &mut avatar.scale, 0.2..=3.0, "×", 2);
                slider_row(ui, l, "Turn", &mut avatar.yaw, -180.0..=180.0, "°", 0);
            });
            ui.label(
                RichText::new(
                    "Saved with the scene. Tip: drag the avatar in the preview to move it; scroll to resize.",
                )
                .color(l.text_faint)
                .small(),
            );
        },
    );
    avatar.locked = locked;
    if reset && !avatar.locked {
        avatar.place(crate::settings::AvatarPlacement::NEUTRAL);
    }
}

// ---------------------------------------------------------------------------
// Pose
// ---------------------------------------------------------------------------

fn pose_section(
    ui: &mut Ui,
    l: &Look,
    pose: &mut PoseSettings,
    state: &mut PanelState,
    info: &PanelInfo,
) {
    // The pose belongs to the scene, like the avatar's position.
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(
                "The pose is part of the scene: Scene → Save scene keeps it, and loading a scene brings its pose back.",
            )
            .color(l.text_faint)
            .small(),
        );
        if info.scene_dirty {
            chip(ui, l, l.warn, "Scene has unsaved changes");
        }
    });
    ui.add_space(4.0);
    let mut reset = false;
    card(
        ui,
        l,
        "Quick pose",
        |ui| reset = reset_link(ui, l),
        |ui| {
            slider_row(ui, l, "Arms down", &mut pose.arms_down, 0.0..=90.0, "°", 0);
            slider_row(
                ui,
                l,
                "Arms forward",
                &mut pose.arms_forward,
                -30.0..=90.0,
                "°",
                0,
            );
            slider_row(
                ui,
                l,
                "Elbow bend",
                &mut pose.elbow_bend,
                0.0..=140.0,
                "°",
                0,
            );
            slider_row(ui, l, "Lean", &mut pose.lean, -30.0..=30.0, "°", 0);
            slider_row(
                ui,
                l,
                "Body turn",
                &mut pose.body_turn,
                -45.0..=45.0,
                "°",
                0,
            );
        },
    );
    if reset {
        let bones = std::mem::take(&mut pose.bones);
        *pose = PoseSettings {
            bones,
            ..PoseSettings::default()
        };
    }

    let has_edits = !pose.bones.is_empty();
    let mut clear = false;

    card(
        ui,
        l,
        "Bone editor",
        |ui| {
            if has_edits {
                clear = reset_link(ui, l);
            }
        },
        |ui| {
            if info.bones.is_empty() {
                ui.label(RichText::new("Waiting for the avatar to load…").color(l.text_faint));
                return;
            }
            if !info.bones.contains(&state.selected_bone) {
                state.selected_bone = info
                    .bones
                    .iter()
                    .find(|b| b.as_str() == "LeftUpperArm")
                    .unwrap_or(&info.bones[0])
                    .clone();
            }
            bodymap::body_map(ui, l, &mut state.selected_bone, info.bones, &pose.bones);
            bodymap::head_chips(ui, l, &mut state.selected_bone, info.bones, &pose.bones);
            bodymap::finger_grid(ui, l, &mut state.selected_bone, info.bones, &pose.bones);
            ui.add_space(4.0);

            let bone = state.selected_bone.clone();
            let mirror = bodymap::mirror_name(&bone).filter(|m| info.bones.contains(m));
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(pretty_bone(&bone))
                        .font(bold(l.text_size * 1.1))
                        .color(l.text),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if button(ui, l, "Reset bone").clicked() {
                        pose.bones.remove(&bone);
                        if state.mirror_edits
                            && let Some(m) = &mirror
                        {
                            pose.bones.remove(m);
                        }
                    }
                    if mirror.is_some() {
                        ui.label(RichText::new("Mirror L/R").color(l.text_dim));
                        toggle(ui, l, &mut state.mirror_edits)
                            .on_hover_text("Apply the same change to the other side, mirrored");
                    }
                });
            });
            let mut values = pose.bones.get(&bone).copied().unwrap_or([0.0; 3]);
            let mut changed = false;
            for (i, axis) in ["Tilt (X)", "Turn (Y)", "Roll (Z)"].into_iter().enumerate() {
                changed |=
                    slider_row(ui, l, axis, &mut values[i], -180.0..=180.0, "°", 0).changed();
            }
            if changed {
                let mut set = |name: &str, v: [f32; 3]| {
                    if v == [0.0; 3] {
                        pose.bones.remove(name);
                    } else {
                        pose.bones.insert(name.to_owned(), v);
                    }
                };
                set(&bone, values);
                if state.mirror_edits
                    && let Some(m) = &mirror
                {
                    set(m, bodymap::mirror_values(values));
                }
            }
            bodymap::edited_chips(ui, l, &mut state.selected_bone, &pose.bones);
        },
    );
    if clear {
        pose.bones.clear();
    }
}

/// "LeftUpperArm" -> "Left upper arm".
/// What a prop is attached to, in words.
fn attach_name(to: &AttachTarget, props: &[(u64, String)]) -> String {
    match to {
        AttachTarget::Scene => "Nothing (stays in the scene)".to_owned(),
        AttachTarget::Bone(bone) => format!("Avatar: {}", pretty_bone(bone).to_lowercase()),
        AttachTarget::Prop(id) => match props.iter().find(|(other, _)| other == id) {
            Some((_, name)) => format!("Prop: {name}"),
            None => "A prop that's gone".to_owned(),
        },
    }
}

pub fn pretty_bone(name: &str) -> String {
    let mut out = String::new();
    for (i, c) in name.chars().enumerate() {
        if c.is_uppercase() && i > 0 {
            out.push(' ');
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Props
// ---------------------------------------------------------------------------

fn props_section(
    ui: &mut Ui,
    l: &Look,
    settings: &mut Settings,
    state: &mut PanelState,
    info: &PanelInfo,
    actions: &mut Vec<Action>,
) {
    scene_card(ui, l, settings, state, info, actions);
    placement_card(ui, l, &mut settings.avatar);
    let has_props = !settings.props.is_empty();
    let all_shown = settings.props.iter().all(|p| p.visible);
    let mut show_all = None;
    card(
        ui,
        l,
        "Props in scene",
        |ui| {
            if primary_button(ui, l, "+ Add prop").clicked() {
                actions.push(Action::AddProp);
            }
            if has_props {
                let label = if all_shown { "Hide all" } else { "Show all" };
                if button(ui, l, label).clicked() {
                    show_all = Some(!all_shown);
                }
            }
            if !info.prop_files.is_empty() {
                egui::ComboBox::from_id_salt("prop_library")
                    .selected_text("From library")
                    .show_ui(ui, |ui| {
                        for entry in info.prop_files {
                            if ui.selectable_label(false, &entry.name).clicked() {
                                actions.push(Action::AddPropFromLibrary(entry.file.clone()));
                            }
                        }
                    });
            }
        },
        |ui| {
            formats_note(ui, l, formats::PROP_FORMATS, formats::PROP_NOTE);
            if settings.props.is_empty() {
                ui.label(RichText::new("Add desks, keyboards, drinks or accessories.").color(l.text_faint));
            }
            let names: HashMap<u64, String> = settings.props.iter().map(|p| (p.id, p.name.clone())).collect();
            for prop in &mut settings.props {
                let selected = state.selected_prop == Some(prop.id);
                let detail = match prop.mode {
                    PropMode::OnProp => format!(
                        "On {} · {}",
                        names.get(&prop.on_prop).map_or("a prop that's gone", String::as_str),
                        prop.file
                    ),
                    PropMode::Static => format!("Static · {}", prop.file),
                    PropMode::Attached => {
                        format!(
                            "On {} · {}",
                            pretty_bone(&prop.bone).to_lowercase(),
                            prop.file
                        )
                    }
                };
                let title = if prop.visible {
                    prop.name.clone()
                } else {
                    format!("{} (hidden)", prop.name)
                };
                // Show or hide right in the list; it stays in the scene.
                ui.horizontal(|ui| {
                    toggle(ui, l, &mut prop.visible).on_hover_text(if prop.visible {
                        "Shown: click to hide (it stays in the scene)"
                    } else {
                        "Hidden: click to show"
                    });
                    if list_item(ui, l, &title, &detail, selected).clicked() {
                        state.selected_prop = Some(prop.id);
                    }
                });
            }
        },
    );

    if let Some(show) = show_all {
        settings.props.iter_mut().for_each(|p| p.visible = show);
    }
    body_parts_card(ui, l, settings);

    if state.selected_prop.is_none() {
        state.selected_prop = settings.props.last().map(|p| p.id);
    }
    let Some(index) = settings
        .props
        .iter()
        .position(|p| Some(p.id) == state.selected_prop)
    else {
        return;
    };

    let mut remove = false;
    let mut duplicate = false;
    let mut attach = None;
    let mut pick = false;
    // The other props it could sit on.
    let id = settings.props[index].id;
    let others: Vec<(u64, String)> = settings
        .props
        .iter()
        .filter(|p| can_attach_to_prop(&settings.props, id, p.id))
        .map(|p| (p.id, p.name.clone()))
        .collect();
    let picking = state.attaching == Some(id);
    let prop = &mut settings.props[index];
    let mut scene_locked = settings.scene.locked;
    let was_locked = scene_locked;
    let mut fit = None;
    card(
        ui,
        l,
        "Selected prop",
        |ui| {
            ui.add_enabled_ui(!was_locked, |ui| {
                if button(ui, l, "Delete").clicked() {
                    remove = true;
                }
                if button(ui, l, "Duplicate").clicked() {
                    duplicate = true;
                }
            });
            ui.add_space(8.0);
            lock_toggle(ui, l, Locks::Scene, &mut scene_locked);
        },
        |ui| prop_editor(ui, l, prop, info, &others, picking, was_locked, &mut attach, &mut pick, &mut fit),
    );
    if let Some(side) = fit {
        actions.push(Action::FitFingers(id, side));
    }
    settings.scene.locked = scene_locked;
    if let Some(to) = attach {
        actions.push(Action::AttachProp(id, to));
        state.attaching = None;
    }
    if pick {
        state.attaching = if picking { None } else { Some(id) };
    }

    if duplicate {
        let mut copy = settings.props[index].clone();
        copy.id = settings.next_prop_id();
        copy.name = format!("{} copy", copy.name);
        copy.position[0] += 0.1;
        state.selected_prop = Some(copy.id);
        settings.props.push(copy);
    }
    if remove {
        // What sat on it stays where it is, in the scene.
        for p in settings.props.iter().filter(|p| p.mode == PropMode::OnProp && p.on_prop == id) {
            actions.push(Action::AttachProp(p.id, AttachTarget::Scene));
        }
        settings.props.remove(index);
        state.selected_prop = settings.props.last().map(|p| p.id);
    }
    prop_library_card(ui, l, state, info, actions);
}

#[allow(clippy::too_many_arguments)]
fn prop_editor(
    ui: &mut Ui,
    l: &Look,
    prop: &mut PropSettings,
    info: &PanelInfo,
    others: &[(u64, String)],
    picking: bool,
    locked: bool,
    attach: &mut Option<AttachTarget>,
    pick: &mut bool,
    fit: &mut Option<crate::handrig::Side>,
) {
    row(ui, l, "Name", |ui| {
        ui.add(egui::TextEdit::singleline(&mut prop.name).desired_width(ui.available_width()));
    });
    row(ui, l, "Visible", |ui| toggle(ui, l, &mut prop.visible));
    if locked {
        ui.label(
            RichText::new("The scene is locked: turn off Scene lock to move, turn, resize or re-attach it.")
                .color(l.accent)
                .small(),
        );
    }
    ui.add_enabled_ui(!locked, |ui| {
        row(ui, l, "Attached to", |ui| {
            let label = if picking { "Cancel" } else { "Pick in preview" };
            if button(ui, l, label)
                .on_hover_text("Click a body part or another prop in the output preview")
                .clicked()
            {
                *pick = true;
            }
            let current = prop.attached_to();
            let text = attach_name(&current, others);
            let mut chosen = current.clone();
            egui::ComboBox::from_id_salt("prop_attach")
                .width(ui.available_width())
                .selected_text(text)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut chosen, AttachTarget::Scene, attach_name(&AttachTarget::Scene, others));
                    let common = ["LeftHand", "RightHand", "Head", "Neck", "Chest", "Hips"];
                    for bone in common.iter().map(|b| (*b).to_owned()).chain(
                        info.bones
                            .iter()
                            .filter(|b| !common.contains(&b.as_str()))
                            .cloned(),
                    ) {
                        let to = AttachTarget::Bone(bone);
                        let label = attach_name(&to, others);
                        ui.selectable_value(&mut chosen, to, label);
                    }
                    for (id, _) in others {
                        let to = AttachTarget::Prop(*id);
                        let label = attach_name(&to, others);
                        ui.selectable_value(&mut chosen, to, label);
                    }
                });
            if chosen != current {
                *attach = Some(chosen);
            }
        });
        ui.label(
            RichText::new(if picking {
                "Click a spot in the output preview: a body part, another prop, or \"Scene\" for none."
            } else {
                "It stays where it is when you attach it, then follows what it's on. The avatar's left hand \
                 is on the right of the picture when it faces you."
            })
            .color(if picking { l.accent } else { l.text_faint })
            .small(),
        );
        let unit = match prop.mode {
            PropMode::Static => "Position (scene)",
            PropMode::Attached => "Offset (bone)",
            PropMode::OnProp => "Offset (prop)",
        };
        vec3_row(ui, l, unit, &mut prop.position, 0.005, " m", 3);
        vec3_row(ui, l, "Rotation", &mut prop.rotation, 0.5, "°", 0);
        log_slider_row(ui, l, "Size", &mut prop.scale, PROP_SCALE.0..=PROP_SCALE.1, "×");
        ui.add_space(6.0 * l.density);
        magnet_rows(ui, l, prop);
        ui.add_space(6.0 * l.density);
        grip_rows(ui, l, prop, info, fit);
    });
}

/// How small and how large a prop can be made (its file's size times this).
pub const PROP_SCALE: (f32, f32) = crate::settings::PROP_SCALE;

/// How each hand's fingers lie on the prop (see `grip`).
fn grip_rows(ui: &mut Ui, l: &Look, prop: &mut PropSettings, info: &PanelInfo, fit: &mut Option<crate::handrig::Side>) {
    use crate::grip::Preset;
    use crate::handrig::Side;
    let id = prop.id;
    for (side, name) in [(Side::Left, "Left hand's fingers"), (Side::Right, "Right hand's fingers")] {
        let grip = match side {
            Side::Left => &mut prop.grips.left,
            Side::Right => &mut prop.grips.right,
        };
        row(ui, l, name, |ui| {
            if button(ui, l, "Fit fingers")
                .on_hover_text("Closes each finger of this hand until it touches the prop")
                .clicked()
            {
                *fit = Some(side);
            }
            let ready = grip.as_ref().map(Preset::of);
            let text = match ready {
                None => "Automatic",
                Some(None) => "Your own",
                Some(Some(preset)) => preset.name(),
            };
            egui::ComboBox::from_id_salt(("prop_grip", name))
                .width(ui.available_width())
                .selected_text(text)
                .show_ui(ui, |ui| {
                    if ui.selectable_label(grip.is_none(), "Automatic").clicked() {
                        *grip = None;
                    }
                    for preset in Preset::ALL {
                        if ui.selectable_label(ready == Some(Some(preset)), preset.name()).clicked() {
                            *grip = Some(preset.curls());
                        }
                    }
                });
        });
        if let Some((_, _, said)) = info.grip_result.as_ref().filter(|(prop, hand, _)| *prop == id && *hand == side) {
            ui.label(RichText::new(said).color(l.text_faint).small());
        }
        let Some(curls) = grip else { continue };
        for (finger, label) in ["Thumb", "Index", "Middle", "Ring", "Little"].into_iter().enumerate() {
            // One slider closes the whole finger; each joint keeps its
            // share (as "Fit fingers" left it).
            let before = curls[finger].iter().sum::<f32>() / 3.0 * 100.0;
            let mut value = before;
            slider_row(ui, l, &format!("    {label}"), &mut value, 0.0..=100.0, "%", 0);
            let by = (value - before) / 100.0;
            if by.abs() > 1e-4 {
                for joint in &mut curls[finger] {
                    *joint = (*joint + by).clamp(0.0, 1.0);
                }
            }
        }
    }
    ui.label(
        RichText::new(
            "A hand that rests on the prop by itself has its fingers closed onto it; pick a shape here to \
             decide them yourself. On a prop no hand rests on, a shape here is held while the prop is shown, \
             whatever the pose or hand tracking would do (for something in a posed hand).",
        )
        .color(l.text_faint)
        .small(),
    );
}

/// What the prop is, and what finds its place by itself because of that
/// (see `magnet`).
fn magnet_rows(ui: &mut Ui, l: &Look, prop: &mut PropSettings) {
    use crate::settings::{HandsOn, PropKind};
    let name = |kind: PropKind| match kind {
        PropKind::Auto => "Automatic",
        PropKind::Mouse => "A mouse",
        PropKind::Keyboard => "A keyboard",
        PropKind::Desk => "A desk",
        PropKind::Other => "Something else",
    };
    row(ui, l, "What it is", |ui| {
        let text = match prop.kind {
            PropKind::Auto => format!("Automatic ({})", name(prop.kind()).to_lowercase()),
            kind => name(kind).to_owned(),
        };
        egui::ComboBox::from_id_salt("prop_kind")
            .width(ui.available_width())
            .selected_text(text)
            .show_ui(ui, |ui| {
                for kind in [PropKind::Auto, PropKind::Mouse, PropKind::Keyboard, PropKind::Desk, PropKind::Other] {
                    let label = if kind == PropKind::Auto { "Automatic (from its name)" } else { name(kind) };
                    ui.selectable_value(&mut prop.kind, kind, label);
                }
            });
    });
    if prop.mode == PropMode::Attached {
        ui.label(
            RichText::new("It's attached to the avatar, so it goes where that body part goes: nothing here snaps.")
                .color(l.text_faint)
                .small(),
        );
        return;
    }
    row(ui, l, "Snaps onto props", |ui| {
        let mut on = prop.sticks();
        if toggle(ui, l, &mut on).changed() {
            prop.sticks = Some(on);
        }
        ui.label(
            RichText::new("Set down close above another prop, it drops onto it and attaches to it")
                .color(l.text_faint)
                .small(),
        );
    });
    row(ui, l, "Hands on it", |ui| {
        let text = |hands: HandsOn| match hands {
            HandsOn::Auto => "Automatic",
            HandsOn::None => "None",
            HandsOn::Left => "The left hand",
            HandsOn::Right => "The right hand",
            HandsOn::Both => "Both hands",
        };
        egui::ComboBox::from_id_salt("prop_hands")
            .width(ui.available_width())
            .selected_text(text(prop.hands))
            .show_ui(ui, |ui| {
                for hands in [HandsOn::Auto, HandsOn::None, HandsOn::Left, HandsOn::Right, HandsOn::Both] {
                    ui.selectable_value(&mut prop.hands, hands, text(hands));
                }
            });
    });
    ui.label(
        RichText::new(
            "A hand that's on it rests there by itself: the arm reaches it and the fingers close onto it, no \
             posing needed. Automatic: the right hand on a mouse, the left on a keyboard (both, without a \
             mouse). With hand tracking, it lets go while the camera sees your hand, and comes back after.",
        )
        .color(l.text_faint)
        .small(),
    );
    row(ui, l, "Slides with the hand", |ui| {
        let mut on = prop.slides();
        if toggle(ui, l, &mut on).changed() {
            prop.grips.slides = Some(on);
        }
        ui.label(
            RichText::new("With one hand on it: it moves across what it's on as your mouse pointer does")
                .color(l.text_faint)
                .small(),
        );
    });
}

// ---------------------------------------------------------------------------
// Camera
// ---------------------------------------------------------------------------

fn camera_section(
    ui: &mut Ui,
    l: &Look,
    camera: &mut CameraSettings,
    info: &PanelInfo,
    actions: &mut Vec<Action>,
) {
    card(
        ui,
        l,
        "Webcam",
        |ui| {
            if button(ui, l, "Refresh").clicked() {
                actions.push(Action::RefreshCameras);
            }
        },
        |ui| {
            row(ui, l, "Device", |ui| {
                const NONE: &str = "None (camera off)";
                let name = if camera.off {
                    NONE.to_owned()
                } else {
                    info.camera_selected
                        .and_then(|i| info.cameras.get(i))
                        .cloned()
                        .unwrap_or_else(|| "No camera found".to_owned())
                };
                egui::ComboBox::from_id_salt("camera_device")
                    .width(ui.available_width())
                    .selected_text(name)
                    .show_ui(ui, |ui| {
                        if ui.selectable_label(camera.off, NONE).clicked() {
                            camera.off = true;
                        }
                        for (i, cam) in info.cameras.iter().enumerate() {
                            let selected = !camera.off && info.camera_selected == Some(i);
                            if ui.selectable_label(selected, cam).clicked() {
                                camera.off = false;
                                camera.device = i as u32;
                                camera.device_name = cam.clone();
                            }
                        }
                    });
            });
            row(ui, l, "Resolution", |ui| {
                let current = RESOLUTIONS
                    .iter()
                    .find(|(w, h, _)| (*w, *h) == (camera.width, camera.height))
                    .map_or_else(
                        || format!("{} × {}", camera.width, camera.height),
                        |(_, _, n)| (*n).to_owned(),
                    );
                egui::ComboBox::from_id_salt("camera_res")
                    .width(ui.available_width())
                    .selected_text(current)
                    .show_ui(ui, |ui| {
                        for (w, h, name) in RESOLUTIONS {
                            if ui
                                .selectable_label((camera.width, camera.height) == (w, h), name)
                                .clicked()
                            {
                                camera.width = w;
                                camera.height = h;
                            }
                        }
                    });
            });
            row(ui, l, "Frame rate", |ui| {
                segmented(
                    ui,
                    l,
                    &mut camera.fps,
                    &[(15, "15"), (24, "24"), (30, "30"), (60, "60")],
                );
            });
            row(ui, l, "Format", |ui| {
                let options: Vec<(PixelFormat, &str)> =
                    PixelFormat::ALL.iter().map(|f| (*f, f.label())).collect();
                segmented(ui, l, &mut camera.format, &options);
            });
            row(ui, l, "Status", |ui| {
                ui.add(egui::Label::new(RichText::new(info.camera_status).color(l.text_faint)).wrap());
            });
        },
    );

    card(
        ui,
        l,
        "Preview",
        |_| {},
        |ui| {
            row(ui, l, "Show camera", |ui| {
                toggle(ui, l, &mut camera.show_preview)
            });
            if camera.show_preview {
                row(ui, l, "Mirror", |ui| {
                    toggle(ui, l, &mut camera.mirror_preview)
                });
                preview_image(ui, l, camera.mirror_preview, info);
            } else {
                ui.label(
                    RichText::new(
                        "Your camera picture is hidden here, so it isn't seen if you stream \
                         this window.",
                    )
                    .color(l.text_faint),
                );
            }
        },
    );
}

pub(super) fn preview_image(ui: &mut Ui, l: &Look, mirror: bool, info: &PanelInfo) {
    match info.preview {
        Some((texture, size)) if size.x > 0.0 => {
            let w = ui.available_width();
            let h = w * size.y / size.x;
            let uv = if mirror {
                egui::Rect::from_min_max(egui::pos2(1.0, 0.0), egui::pos2(0.0, 1.0))
            } else {
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0))
            };
            ui.add(
                egui::Image::new(egui::load::SizedTexture::new(texture, Vec2::new(w, h)))
                    .uv(uv)
                    .corner_radius(radius(l.control_radius)),
            );
        }
        _ => {
            ui.label(RichText::new("No camera picture yet.").color(l.text_faint));
        }
    }
}

// ---------------------------------------------------------------------------
// Tracking
// ---------------------------------------------------------------------------

fn tracking_section(
    ui: &mut Ui,
    l: &Look,
    tracking: &mut TrackingSettings,
    voice: &mut VoiceSettings,
    cutouts: &mut crate::settings::CutoutSettings,
    info: &PanelInfo,
    actions: &mut Vec<Action>,
) {
    let mut reset = false;
    card(
        ui,
        l,
        "Face tracking",
        |ui| reset = reset_link(ui, l),
        |ui| {
            row(ui, l, "Enabled", |ui| {
                toggle(ui, l, &mut tracking.enabled);
                if tracking.enabled {
                    let text = if info.tracking {
                        format!("{:.1} ms per frame", info.tracking_ms)
                    } else {
                        "Looking for a face…".to_owned()
                    };
                    ui.label(RichText::new(text).color(l.text_faint).small());
                }
            });
            row(ui, l, "Neutral pose", |ui| {
                if primary_button(ui, l, "Recalibrate").clicked() {
                    actions.push(Action::Recalibrate);
                }
                ui.label(
                    RichText::new("Look straight at the camera, mouth closed")
                        .color(l.text_faint)
                        .small(),
                );
            });
            slider_row(
                ui,
                l,
                "Head strength",
                &mut tracking.head_strength,
                0.0..=1.5,
                "×",
                2,
            );
            slider_row(
                ui,
                l,
                "Smoothing",
                &mut tracking.smoothing,
                0.0..=1.0,
                "",
                2,
            );
        },
    );

    card(
        ui,
        l,
        "Mouth",
        |_| {},
        |ui| {
            row(ui, l, "Live", |ui| {
                meter(ui, l, info.mouth_level);
            });
            slider_row(
                ui,
                l,
                "Sensitivity",
                &mut tracking.mouth_gain,
                0.2..=4.0,
                "×",
                2,
            );
            slider_row(
                ui,
                l,
                "Mouth range",
                &mut tracking.mouth_range,
                1.0..=3.0,
                "×",
                2,
            );
            row(ui, l, "Shape", |ui| {
                segmented(
                    ui,
                    l,
                    &mut tracking.mouth_shape,
                    &[
                        (MouthShape::A, "A"),
                        (MouthShape::O, "O"),
                        (MouthShape::Both, "A + O"),
                    ],
                );
            });
            ui.label(
                RichText::new(
                    "Live shows how open the avatar's mouth is asked to be (from the camera, \
                     and your voice if that's on). If it reaches the end but the avatar \
                     barely opens, its mouth shape is small: raise Mouth range or try the \
                     O shape.",
                )
                .color(l.text_faint)
                .small(),
            );
        },
    );

    voice_card(ui, l, voice, info, actions);

    card(
        ui,
        l,
        "Hands",
        |_| {},
        |ui| {
            slider_row(ui, l, "Snap to props", &mut tracking.hand_snap, 0.0..=0.6, " arm", 2);
            ui.label(
                RichText::new(
                    "How near your hand has to come to its mouse or keyboard (in the avatar's arm lengths) for the \
                     avatar's to snap onto it, while the camera sees it. Smaller: your hand moves freely closer to \
                     the prop; 0: never while the camera sees it. Out of the camera's sight, the hand always goes \
                     back to its prop.",
                )
                .color(l.text_faint)
                .small(),
            );
            row(ui, l, "Real mouse", |ui| {
                toggle(ui, l, &mut tracking.mouse_moves);
                ui.label(
                    RichText::new(
                        "The avatar's mouse moves as your mouse does: with the pointer on the desktop, and in \
                         games that hide the pointer, by how the mouse itself moves (only movement is read, no \
                         clicks or keys)",
                    )
                    .color(l.text_faint)
                    .small(),
                );
            });
            if tracking.mouse_moves {
                slider_row(ui, l, "Mouse in games", &mut tracking.game_mouse, 0.2..=5.0, "×", 2);
                ui.label(
                    RichText::new(
                        "How far the avatar's mouse moves for yours while a game hides the pointer. It drifts back \
                         to the middle when you stop, as yours would on its pad.",
                    )
                    .color(l.text_faint)
                    .small(),
                );
            }
            row(ui, l, "Hand tracking", |ui| {
                toggle(ui, l, &mut tracking.hands);
                if tracking.hands {
                    let (dot, text) = match info.hands_seen {
                        [true, true] => (l.good, "Both hands"),
                        [true, false] => (l.good, "Left hand"),
                        [false, true] => (l.good, "Right hand"),
                        [false, false] => (l.text_faint, "No hands in view"),
                    };
                    chip(ui, l, dot, text);
                } else {
                    ui.label(
                        RichText::new("The avatar's arms, hands and fingers follow yours")
                            .color(l.text_faint)
                            .small(),
                    );
                }
            });
            if !tracking.hands {
                return;
            }
            row(ui, l, "Fingers", |ui| {
                toggle(ui, l, &mut tracking.hand_fingers);
            });
            slider_row(ui, l, "Reach", &mut tracking.hand_reach, 0.5..=1.6, "×", 2);
            calibrate_row(
                ui,
                l,
                crate::calibrate::Kind::Hands,
                info,
                actions,
                "Line the avatar's hands up with yours: hold both hands up beside your face, then reach toward the camera",
            );
            let mut reset = false;
            ui.horizontal(|ui| {
                ui.label(RichText::new("Fine-tune hands").color(l.text_dim).small());
                reset = reset_link(ui, l);
            });
            slider_row(ui, l, "Sideways", &mut tracking.hand_range[0], 0.3..=2.5, "×", 2);
            slider_row(ui, l, "Up and down", &mut tracking.hand_range[1], 0.3..=2.5, "×", 2);
            slider_row(ui, l, "Toward camera", &mut tracking.hand_range[2], 0.3..=2.5, "×", 2);
            slider_row(ui, l, "Wider", &mut tracking.hand_offset[0], -0.5..=0.5, " arm", 2);
            slider_row(ui, l, "Higher", &mut tracking.hand_offset[1], -0.5..=0.5, " arm", 2);
            slider_row(ui, l, "Forward", &mut tracking.hand_offset[2], -0.5..=0.5, " arm", 2);
            if reset {
                tracking.hand_reach = 1.0;
                tracking.hand_range = [1.0; 3];
                tracking.hand_offset = [0.0; 3];
            }
            row(ui, l, "Swap hands", |ui| {
                toggle(ui, l, &mut tracking.hands_swap);
                ui.label(
                    RichText::new("If the wrong arm moves (cameras that mirror their picture). Each hand stays on its own side")
                        .color(l.text_faint)
                        .small(),
                );
            });
            ui.label(
                RichText::new(
                    "Hold a hand up where the camera sees it and the arm on that side of the screen follows, \
                     like a mirror; out of view, the arm goes back to its pose. It uses the same webcam as the \
                     face, and adds to the tracking time shown under Output → Performance. Works best with the \
                     whole hand in the picture and your face in view.",
                )
                .color(l.text_faint)
                .small(),
            );
        },
    );

    card(
        ui,
        l,
        "Eyes",
        |_| {},
        |ui| {
            row(ui, l, "Live", |ui| {
                meter(ui, l, info.blink_level);
            });
            slider_row(
                ui,
                l,
                "Sensitivity",
                &mut tracking.blink_gain,
                0.2..=3.0,
                "×",
                2,
            );
        },
    );

    card(
        ui,
        l,
        "Upper body",
        |_| {},
        |ui| {
            row(ui, l, "Follow my head", |ui| {
                toggle(ui, l, &mut tracking.body);
                ui.label(
                    RichText::new("The body leans and turns with where your head goes")
                        .color(l.text_faint)
                        .small(),
                );
            });
            slider_row(ui, l, "How far", &mut tracking.body_gain, 0.2..=3.0, "×", 2);
            row(ui, l, "Hands stay put", |ui| {
                toggle(ui, l, &mut tracking.body_hands_stay);
                ui.label(
                    RichText::new("They stay on the mouse and keyboard while the body leans")
                        .color(l.text_faint)
                        .small(),
                );
            });
            ui.add(
                egui::Label::new(
                    RichText::new(
                        "Move sideways and the body leans that way; come nearer and it leans in; turn or \
                         tilt your head and it goes a little along. It's worked out from your head alone, so \
                         it costs nothing extra, and it's measured from where your head rests: sit as you \
                         usually do and press C.",
                    )
                    .color(l.text_faint)
                    .small(),
                )
                .wrap(),
            );
        },
    );

    card(
        ui,
        l,
        "Idle",
        |_| {},
        |ui| {
            row(ui, l, "Breathing", |ui| {
                toggle(ui, l, &mut tracking.idle_breathing);
                ui.label(RichText::new("The chest rises and falls slowly").color(l.text_faint).small());
            });
            row(ui, l, "When you're away", |ui| {
                toggle(ui, l, &mut tracking.idle_away);
                ui.label(RichText::new("While the camera doesn't see your face, the head moves a little, the eyes look about and the avatar blinks").color(l.text_faint).small());
            });
            slider_row(ui, l, "How much", &mut tracking.idle_strength, 0.0..=2.0, "×", 2);
        },
    );

    card(
        ui,
        l,
        "Brows, smile and eye direction",
        |_| {},
        |ui| {
            let (brow, smile, gaze) = info.face_levels;
            let [has_brows, has_smile, has_eyes] = info.face_shows;
            if cutouts.enabled {
                ui.add(
                    egui::Label::new(
                        RichText::new(
                            "Face cutouts are on: they show your real eyes and mouth, so the avatar's own \
                             aren't moved, and what's covered isn't tracked (blinks and eye direction with \
                             the eye cutouts; mouth, lip sync and smile with the mouth cutout; brows with \
                             either). It all comes back when the cutouts go off.",
                        )
                        .color(l.accent)
                        .small(),
                    )
                    .wrap(),
                );
            }
            let missing = |ui: &mut Ui, has: bool, what: &str| {
                if !has {
                    ui.label(RichText::new(what).color(l.text_faint).small());
                }
            };
            row(ui, l, "Brows", |ui| {
                toggle(ui, l, &mut tracking.brows);
                // (Middle: at rest.)
                meter(ui, l, (brow + 1.0) / 2.0);
            });
            missing(ui, has_brows, "This avatar has no brow shapes to move.");
            row(ui, l, "Smile", |ui| {
                toggle(ui, l, &mut tracking.smile);
                meter(ui, l, smile);
            });
            missing(ui, has_smile, "This avatar has no smile shape for the mouth alone.");
            row(ui, l, "Finer face", |ui| {
                toggle(ui, l, &mut tracking.fine);
                ui.label(
                    RichText::new("A crooked smile, a frown, wide eyes; from a phone also cheeks, tongue and more")
                        .color(l.text_faint)
                        .small(),
                );
            });
            slider_row(ui, l, "Strength", &mut tracking.face_gain, 0.2..=3.0, "×", 2);
            row(ui, l, "Mouth shape", |ui| {
                toggle(ui, l, &mut tracking.mouth_follows_shape);
                ui.label(
                    RichText::new("A wide mouth leans toward \"ee\", a pursed one toward \"oo\"")
                        .color(l.text_faint)
                        .small(),
                );
            });
            row(ui, l, "Eye direction", |ui| {
                toggle(ui, l, &mut tracking.gaze);
                meter(ui, l, (gaze.0 + 1.0) / 2.0);
            });
            row(ui, l, "Up and down", |ui| {
                meter(ui, l, (gaze.1 + 1.0) / 2.0);
            });
            missing(ui, has_eyes, "This avatar's eyes can't turn (no eye bones or look shapes).");
            slider_row(ui, l, "Eye reach", &mut tracking.gaze_gain, 0.2..=3.0, "×", 2);
            ui.add(
                egui::Label::new(
                    RichText::new(
                        "The meters show what the camera sees of you, whatever the avatar can do with it. \
                         They're measured against your face at rest: look straight at the screen with a \
                         relaxed face and press C to set that. The face cutouts cover the avatar's own \
                         eyes and mouth, so with them on only the brows show.",
                    )
                    .color(l.text_faint)
                    .small(),
                )
                .wrap(),
            );
        },
    );

    card(
        ui,
        l,
        "Face cutouts",
        |_| {},
        |ui| cutout_size_rows(ui, l, cutouts),
    );
    if reset {
        let enabled = tracking.enabled;
        *tracking = TrackingSettings {
            enabled,
            ..TrackingSettings::default()
        };
    }
}

/// Microphone lip sync: the mouth follows your voice.
fn voice_card(ui: &mut Ui, l: &Look, voice: &mut VoiceSettings, info: &PanelInfo, actions: &mut Vec<Action>) {
    const DEFAULT: &str = "Default microphone";
    let mic = &info.mic;
    let mut reset = false;
    card(
        ui,
        l,
        "Voice",
        |ui| reset = reset_link(ui, l),
        |ui| {
            row(ui, l, "Lip sync", |ui| {
                toggle(ui, l, &mut voice.enabled);
                let text = if voice.enabled {
                    mic.status
                } else {
                    "The mouth follows your voice through the microphone. Turns face cutouts off."
                };
                ui.add(egui::Label::new(RichText::new(text).color(l.text_faint).small()).wrap());
            });
            row(ui, l, "Microphone", |ui| {
                if button(ui, l, "Refresh").clicked() {
                    actions.push(Action::RefreshMicrophones);
                }
                let name = if voice.device.is_empty() { DEFAULT } else { voice.device.as_str() };
                egui::ComboBox::from_id_salt("voice_device")
                    .width(ui.available_width())
                    .selected_text(name)
                    .show_ui(ui, |ui| {
                        if ui.selectable_label(voice.device.is_empty(), DEFAULT).clicked() {
                            voice.device.clear();
                        }
                        for name in mic.devices {
                            if ui.selectable_label(voice.device == *name, name).clicked() {
                                voice.device.clone_from(name);
                            }
                        }
                    });
            });
            if !voice.enabled {
                ui.label(
                    RichText::new(
                        "Keeps the mouth moving when the camera loses your face. The sound is only \
                         measured on this PC: nothing is recorded, kept or sent anywhere.",
                    )
                    .color(l.text_faint)
                    .small(),
                );
                return;
            }
            row(ui, l, "Level", |ui| {
                if button(ui, l, "Set gate from room")
                    .on_hover_text("Stay quiet for a second or two, then click: the gate goes just above the room's noise")
                    .clicked()
                {
                    actions.push(Action::VoiceGateFromRoom);
                }
                voice_meter(ui, l, mic.db, voice.gate_db, mic.level > 0.0);
            });
            slider_row(ui, l, "Noise gate", &mut voice.gate_db, -70.0..=-15.0, " dB", 0);
            slider_row(ui, l, "Sensitivity", &mut voice.sensitivity, 0.3..=3.0, "×", 2);
            row(ui, l, "Moves the mouth", |ui| {
                segmented(
                    ui,
                    l,
                    &mut voice.mode,
                    &[
                        (VoiceMode::WithCamera, "With the camera"),
                        (VoiceMode::FaceLost, "When the face is lost"),
                        (VoiceMode::VoiceOnly, "Voice only"),
                    ],
                );
            });
            row(ui, l, "Consonants", |ui| {
                toggle(ui, l, &mut voice.consonants);
                ui.label(RichText::new("The mouth closes on \"p\" and \"b\", narrows on \"s\" and \"f\"").color(l.text_dim).small());
            });
            row(ui, l, "Vowel shapes", |ui| {
                toggle(ui, l, &mut voice.vowels);
                if voice.vowels {
                    vowel_bars(ui, l, mic);
                }
            });
            let missing: Vec<&str> = ["A", "I", "U", "E", "O"]
                .into_iter()
                .zip(mic.vowel_shapes)
                .filter_map(|(name, has)| (!has).then_some(name))
                .collect();
            let shapes = if !voice.vowels {
                "Off: your voice opens the shape chosen under Mouth.".to_owned()
            } else if missing.is_empty() {
                "This avatar has all five vowel shapes.".to_owned()
            } else if missing.len() == 5 {
                "This avatar has no mouth shapes, so its mouth can't move.".to_owned()
            } else {
                format!(
                    "This avatar has no {} shape{}; the nearest one it has is used instead.",
                    missing.join(", "),
                    if missing.len() == 1 { "" } else { "s" }
                )
            };
            ui.label(
                RichText::new(format!(
                    "The bar is how loud the microphone hears you; the line is the noise gate. Set the \
                     gate so the bar stays left of it when you're quiet. {shapes} Nothing is recorded, \
                     kept or sent anywhere."
                ))
                .color(l.text_faint)
                .small(),
            );
        },
    );
    if reset {
        *voice = VoiceSettings {
            enabled: voice.enabled,
            device: std::mem::take(&mut voice.device),
            ..VoiceSettings::default()
        };
    }
}

/// Loudness from -80 to 0 dB, with a line at the noise gate.
pub(super) fn voice_meter(ui: &mut Ui, l: &Look, db: f32, gate_db: f32, open: bool) {
    let h = (l.text_size * 0.75).round();
    let w = ui.available_width() - l.text_size * 4.2;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w.max(40.0), h), Sense::hover());
    let r = egui::CornerRadius::same((h / 2.0) as u8);
    ui.painter().rect_filled(rect, r, l.control_hover);
    let at = |db: f32| ((db + 80.0) / 80.0).clamp(0.0, 1.0);
    let v = at(db);
    if v > 0.0 {
        let fill = egui::Rect::from_min_size(rect.min, Vec2::new(rect.width() * v, h));
        ui.painter().rect_filled(fill, r, if open { l.accent } else { l.text_faint });
    }
    let x = rect.left() + rect.width() * at(gate_db);
    ui.painter().line_segment(
        [egui::pos2(x, rect.top() - 3.0), egui::pos2(x, rect.bottom() + 3.0)],
        egui::Stroke::new(2.0_f32, l.text),
    );
    ui.label(RichText::new(format!("{db:.0} dB")).color(l.text_dim).small());
}

/// Five small bars: how much the voice sounds like each vowel right now.
fn vowel_bars(ui: &mut Ui, l: &Look, mic: &MicView) {
    let h = (l.text_size * 1.3).round();
    let bar = (l.text_size * 0.7).round();
    let gap = (l.text_size * 0.95).round();
    let (rect, _) = ui.allocate_exact_size(Vec2::new((bar + gap) * 5.0, h), Sense::hover());
    let font = egui::FontId::proportional(l.text_size * 0.72);
    for (i, name) in ["A", "I", "U", "E", "O"].into_iter().enumerate() {
        let x = rect.left() + (bar + gap) * i as f32;
        let has = mic.vowel_shapes[i];
        let track = egui::Rect::from_min_size(egui::pos2(x, rect.top()), Vec2::new(bar, h));
        ui.painter().rect_filled(track, radius(3.0), l.control_hover);
        let amount = (mic.vowels[i] * mic.level.min(1.0) * 1.5).clamp(0.0, 1.0);
        if amount > 0.01 {
            let fill = egui::Rect::from_min_max(
                egui::pos2(x, track.bottom() - h * amount),
                track.right_bottom(),
            );
            ui.painter().rect_filled(fill, radius(3.0), if has { l.accent } else { l.text_faint });
        }
        ui.painter().text(
            egui::pos2(track.right() + 2.0, track.center().y),
            egui::Align2::LEFT_CENTER,
            name,
            font.clone(),
            if has { l.text_dim } else { l.text_faint },
        );
    }
}

// ---------------------------------------------------------------------------
// Output
// ---------------------------------------------------------------------------

/// "Snapera Camera": a webcam any app can pick, showing the output.
fn virtual_camera_card(
    ui: &mut Ui,
    l: &Look,
    output: &mut OutputSettings,
    info: &PanelInfo,
    actions: &mut Vec<Action>,
) {
    let v = &info.vcam;
    card(
        ui,
        l,
        "Virtual camera",
        |_| {},
        |ui| {
            row(ui, l, "Snapera Camera", |ui| {
                ui.add_enabled_ui(v.supported && v.installed, |ui| {
                    toggle(ui, l, &mut output.virtual_camera);
                });
                let (dot, text) = if !v.supported {
                    (l.text_faint, "Needs Windows 11")
                } else if v.busy {
                    (l.accent, "Working…")
                } else if v.in_use {
                    (l.good, "In use by an app")
                } else if v.running {
                    (l.good, "Ready")
                } else if !v.installed {
                    (l.text_faint, "Not installed")
                } else {
                    (l.text_faint, "Off")
                };
                chip(ui, l, dot, text);
            });
            // The chip already says "Not installed" / "Off".
            let redundant = ["Not installed yet", "Turned off"].contains(&v.message.as_str());
            if !v.message.is_empty() && !redundant {
                ui.label(RichText::new(&v.message).color(l.text_faint).small());
            }
            if let Some(problem) = &v.problem {
                ui.add(egui::Label::new(RichText::new(problem).color(l.warn).small()).wrap());
            }
            if v.supported {
                ui.horizontal(|ui| {
                    if v.installed {
                        if button(ui, l, "Reinstall")
                            .on_hover_text("Repairs the camera; asks Windows for permission")
                            .clicked()
                        {
                            actions.push(Action::InstallCamera(true));
                        }
                        if button(ui, l, "Uninstall").clicked() {
                            actions.push(Action::InstallCamera(false));
                        }
                    } else {
                        let r = ui.add_enabled_ui(!v.busy, |ui| {
                            primary_button(ui, l, "Install Snapera Camera")
                        });
                        if r.inner
                            .on_hover_text("One time only. Windows asks for permission.")
                            .clicked()
                        {
                            actions.push(Action::InstallCamera(true));
                        }
                    }
                    if button(ui, l, "Log").on_hover_text("Open the camera's log file").clicked() {
                        actions.push(Action::OpenCameraLog);
                    }
                });
                ui.label(
                    RichText::new(
                        "Pick \"Snapera Camera\" in Discord, Zoom, Teams, OBS or a browser. \
                         Frames are only copied while an app is watching.",
                    )
                    .color(l.text_faint)
                    .small(),
                );
            }
        },
    );
}

/// Spout2: the output as a texture other apps on this computer can show.
/// The heading of the second half of a section that holds two things.
fn section_title(ui: &mut Ui, l: &Look, text: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(text).font(bold(l.text_size * 1.15)).color(l.text));
    ui.add_space(6.0);
}

/// The Spout2 plugin for OBS: whether it's there, a link to it, and
/// installing it from here once the user has said yes.
fn obs_plugin_rows(ui: &mut Ui, l: &Look, state: &mut PanelState, info: &PanelInfo, actions: &mut Vec<Action>) {
    use crate::obs_plugin::{Install, PAGE_URL, VERSION};
    let (installed, install) = &info.obs_plugin;
    let note = |ui: &mut Ui, text: &str, color: egui::Color32| {
        ui.add(egui::Label::new(RichText::new(text).color(color).small()).wrap());
    };
    row(ui, l, "OBS plugin", |ui| {
        let (dot, text) = match (installed, install) {
            (_, Install::Downloading) => (l.accent, "Downloading…"),
            (true, _) => (l.good, "Installed"),
            (false, Install::Started) => (l.accent, "Installer open"),
            (false, _) => (l.text_faint, "Not found"),
        };
        chip(ui, l, dot, text);
        if button(ui, l, "Open its page").on_hover_text(PAGE_URL).clicked() {
            ui.ctx().open_url(egui::OpenUrl::new_tab(PAGE_URL));
        }
        let busy = *install == Install::Downloading;
        let label = if *installed { "Install again" } else { "Install it" };
        if cfg!(windows)
            && !state.confirm_obs_plugin
            && ui.add_enabled_ui(!busy, |ui| button(ui, l, label)).inner.clicked()
        {
            state.confirm_obs_plugin = true;
        }
    });
    if state.confirm_obs_plugin {
        note(
            ui,
            &format!(
                "Snapera will download the Spout2 plugin's own installer (version {VERSION}, from the plugin's \
                 page on GitHub, 0.4 MB), check that it's exactly that file, and open it. The installer asks \
                 Windows for permission and does the rest. Close OBS first."
            ),
            l.accent,
        );
        ui.horizontal(|ui| {
            if primary_button(ui, l, "Download and install").clicked() {
                actions.push(Action::InstallObsPlugin);
                state.confirm_obs_plugin = false;
            }
            if button(ui, l, "Cancel").clicked() {
                state.confirm_obs_plugin = false;
            }
        });
    }
    match install {
        Install::Started => note(
            ui,
            "The plugin's installer is open: follow it, then start OBS and add a \"Spout2 Capture\" source.",
            l.text_dim,
        ),
        Install::Failed(why) => note(ui, why, l.warn),
        _ => {}
    }
}

/// The three places the output can go, each with what's good and what's
/// not about it, and which one suits this PC.
fn output_to_card(ui: &mut Ui, l: &Look, output: &mut OutputSettings, state: &mut PanelState, info: &PanelInfo) {
    let now = output.output_to();
    let advice = info.output_advice.as_ref();
    let choices: [(OutputTo, &str, &str, &str); 3] = [
        (
            OutputTo::Window,
            "OBS window",
            "The lightest: no frames are copied off the graphics card.",
            "Snapera's window has to stay open showing only the output, OBS removes the background color with \
             a chroma key, and it's for OBS (or another app that captures windows) only.",
        ),
        (
            OutputTo::Spout,
            "Spout",
            "A transparent background, so no chroma key and clean edges. Snapera's window can sit anywhere, \
             controls showing.",
            "OBS needs the Spout2 plugin. Windows only. Without DLSS or FSR 4/3.1, every frame is copied off \
             the graphics card.",
        ),
        (
            OutputTo::Camera,
            "Snapera Camera",
            "Shows up as a webcam in any app: Discord, Zoom, Teams, browsers, OBS. Frames are only copied \
             while an app is watching.",
            "No transparency: the background color stays, to key out where the app can. Needs Windows 11 and \
             a one-time install.",
        ),
    ];
    let mut pick = None;
    card(
        ui,
        l,
        "Where the output goes",
        |_| {},
        |ui| {
            for (to, name, good, but) in choices {
                let selected = now == to;
                let suggested = advice.is_some_and(|(pick, _)| *pick == to);
                ui.horizontal(|ui| {
                    if ui.radio(selected, RichText::new(name).color(l.text).strong()).clicked() && !selected {
                        pick = Some(to);
                    }
                    if suggested {
                        chip(ui, l, l.good, "Suggested for this PC");
                    }
                });
                ui.indent(("output-to", name), |ui| {
                    let line = |ui: &mut Ui, mark: &str, color: egui::Color32, text: &str| {
                        ui.horizontal_top(|ui| {
                            ui.label(RichText::new(mark).color(color).small().strong());
                            ui.add(egui::Label::new(RichText::new(text).color(l.text_dim).small()).wrap());
                        });
                    };
                    line(ui, "+", l.good, good);
                    line(ui, "−", l.warn, but);
                    if suggested && let Some((_, why)) = advice {
                        ui.add(egui::Label::new(RichText::new(why).color(l.good).small()).wrap());
                    }
                });
                ui.add_space(6.0);
            }
            ui.add(
                egui::Label::new(
                    RichText::new(
                        "The suggestion is for streaming with OBS, and it's a rule of thumb from this PC's \
                         graphics card and processor, not a measurement. For calls (Discord, Zoom, Teams), \
                         Snapera Camera is the one that works.",
                    )
                    .color(l.text_faint)
                    .small(),
                )
                .wrap(),
            );
        },
    );
    if let Some(to) = pick {
        output.send_to(to);
        if to == OutputTo::Window {
            state.clean = true;
        }
    }
}

fn spout_card(
    ui: &mut Ui,
    l: &Look,
    output: &mut OutputSettings,
    state: &mut PanelState,
    info: &PanelInfo,
    actions: &mut Vec<Action>,
) {
    use crate::spout::SpoutStatus;
    let supported = info.spout != SpoutStatus::Unsupported;
    card(
        ui,
        l,
        "Spout2",
        |_| {},
        |ui| {
            row(ui, l, "Send to Spout", |ui| {
                ui.add_enabled_ui(supported, |ui| toggle(ui, l, &mut output.spout));
                let (dot, text) = match &info.spout {
                    SpoutStatus::Unsupported => (l.text_faint, "Needs Windows".to_owned()),
                    SpoutStatus::Off => (l.text_faint, "Off".to_owned()),
                    SpoutStatus::Sending { width, height, direct } => (
                        l.good,
                        format!("Sending {width} × {height}{}", if *direct { ", no copy" } else { "" }),
                    ),
                    SpoutStatus::Failed(_) => (l.warn, "Not sending".to_owned()),
                };
                chip(ui, l, dot, &text);
            });
            if let SpoutStatus::Failed(why) = &info.spout {
                ui.add(egui::Label::new(RichText::new(why).color(l.warn).small()).wrap());
            }
            ui.add(
                egui::Label::new(
                    RichText::new(format!(
                        "Other apps on this computer see the output as \"{}\", with nothing behind the avatar \
                         (the background color isn't used). In OBS: add a \"Spout2 Capture\" source (it comes \
                         with the Spout2 plugin for OBS, below) and set its composite mode to premultiplied \
                         alpha. It works with any upscaler; the virtual camera is off meanwhile. Frames are \
                         shared on the graphics card itself (\"no copy\" above) wherever the graphics driver \
                         can; otherwise each one is copied off it, whether or not anything is receiving.",
                        crate::spout::SENDER_NAME
                    ))
                    .color(l.text_faint)
                    .small(),
                )
                .wrap(),
            );
            if let (SpoutStatus::Sending { direct: false, .. }, Some(why)) = (&info.spout, &info.spout_copy_reason) {
                ui.add(
                    egui::Label::new(
                        RichText::new(format!(
                            "Sharing without the copy isn't in use ({why}), so each frame is copied off the \
                             graphics card. Everything still works."
                        ))
                        .color(l.text_dim)
                        .small(),
                    )
                    .wrap(),
                );
            }
            obs_plugin_rows(ui, l, state, info, actions);
        },
    );
}

fn output_section(
    ui: &mut Ui,
    l: &Look,
    output: &mut OutputSettings,
    tracking: &mut TrackingSettings,
    state: &mut PanelState,
    info: &PanelInfo,
    actions: &mut Vec<Action>,
) {
    output_to_card(ui, l, output, state, info);
    virtual_camera_card(ui, l, output, info, actions);
    spout_card(ui, l, output, state, info, actions);

    card(
        ui,
        l,
        "Performance",
        |_| {},
        |ui| {
            row(ui, l, "Game first", |ui| {
                toggle(ui, l, &mut output.low_priority);
                ui.label(
                    RichText::new("Lower priority, so games get the CPU first")
                        .color(l.text_faint)
                        .small(),
                );
            });
            row(ui, l, "Tracking rate", |ui| {
                segmented(
                    ui,
                    l,
                    &mut tracking.max_fps,
                    &[(15, "15"), (24, "24"), (30, "30"), (60, "60")],
                );
                ui.label(RichText::new("fps").color(l.text_faint).small());
            });
            row(ui, l, "Tracking threads", |ui| {
                segmented(
                    ui,
                    l,
                    &mut tracking.threads,
                    &[(0, "Auto"), (1, "1"), (2, "2"), (4, "4")],
                )
                .on_hover_text(
                    "How many processor threads the face (and hand) models may use. More can make each \
                     tracked frame quicker, at the cost of processor time a game would otherwise have. \
                     Auto: 2 on a processor with 12 threads or more, else 1. Watch \"tracking … ms\" \
                     under Right now to see what it does on this PC.",
                );
            });
            row(ui, l, "Render size", |ui| {
                segmented(
                    ui,
                    l,
                    &mut output.render_scale,
                    &[
                        (RenderScale::Native, "Native"),
                        (RenderScale::Quality, "Quality"),
                        (RenderScale::Balanced, "Balanced"),
                        (RenderScale::Performance, "Performance"),
                    ],
                );
            });
            let (rw, rh) = crate::upscale::render_size(output.width, output.height, output.render_scale);
            if output.render_scale != RenderScale::Native {
                row(ui, l, "Upscaler", |ui| {
                    let before = output.upscaler;
                    segmented(
                        ui,
                        l,
                        &mut output.upscaler,
                        &[
                            (Upscaler::Fsr1, "FSR 1"),
                            (Upscaler::FsrSdk, "FSR 4 / 3.1"),
                            (Upscaler::Dlss, "DLSS"),
                        ],
                    )
                    .on_hover_text(
                        "FSR 1: built in, works on every graphics card.\n\
                         FSR 4 / 3.1: AMD's own upscaler, which builds each picture from several frames. \
                         FSR 4 on Radeon cards that support it, FSR 3.1 on the others. Needs the Vulkan \
                         renderer and AMD's files in assets\\fsr.\n\
                         DLSS: NVIDIA's upscaler, for GeForce RTX cards. Needs the Vulkan renderer and \
                         nvngx_dlss.dll beside the Snapera Live program.",
                    );
                    let up = &info.upscale;
                    let (dot, text) = match (&up.sdk_version, up.mode) {
                        (Some(v), crate::upscale::Mode::Sdk) => (l.good, v.clone()),
                        (None, crate::upscale::Mode::Sdk) => (l.accent, "Starting…".to_owned()),
                        (_, crate::upscale::Mode::Dlss) => (
                            l.good,
                            match &info.upscale.dlss_version {
                                Some(version) => format!("{} running", crate::dlss::name_of(version)),
                                None => "DLSS running".to_owned(),
                            },
                        ),
                        _ => (l.good, "FSR 1".to_owned()),
                    };
                    chip(ui, l, dot, &text);
                    // The first time DLSS is chosen with something still
                    // to do, say what; afterwards it's a button away.
                    let needs = info.upscale.dlss;
                    if output.upscaler == Upscaler::Dlss {
                        if before != Upscaler::Dlss && !output.dlss_help_seen && !needs.ready() {
                            output.dlss_help_seen = true;
                            state.dlss_help = true;
                        }
                        if !needs.ready() && button(ui, l, "Setup help").clicked() {
                            state.dlss_help = true;
                        }
                    }
                });
                if let Some(note) = &info.upscale.sdk_note {
                    ui.label(RichText::new(note).color(l.warn).small());
                }
                if info.upscale.mode == crate::upscale::Mode::Dlss {
                    // Which DLSS: the library's own version, and the model
                    // NVIDIA says that version uses when left to choose.
                    let version = info.upscale.dlss_version.as_deref();
                    let text = match (version, version.and_then(crate::dlss::default_model)) {
                        (Some(v), Some(model)) => format!(
                            "{} is upscaling the picture, with NVIDIA's transformer model (preset {model}): \
                             its own choice for these render sizes, which Snapera leaves to it. Library {v}.",
                            crate::dlss::name_of(v)
                        ),
                        (Some(v), None) => format!(
                            "{} is upscaling the picture, with the model it chooses itself. Library {v}.",
                            crate::dlss::name_of(v)
                        ),
                        (None, _) => "DLSS is upscaling the picture. (Its version couldn't be read from the library.)".to_owned(),
                    };
                    ui.add(egui::Label::new(RichText::new(text).color(l.text_dim).small()).wrap());
                    ui.label(
                        RichText::new("Sharpness is FSR's: DLSS does its own.")
                            .color(l.text_faint)
                            .small(),
                    );
                } else {
                    slider_row(ui, l, "Sharpness", &mut output.sharpness, 0.0..=1.0, "", 2);
                }
            }
            ui.label(
                RichText::new(if output.render_scale == RenderScale::Native {
                    format!(
                        "Native renders the avatar at the output's {} × {}. The others render it smaller and \
                         upscale it with FSR 1: lighter on the graphics card, slightly softer.",
                        output.width, output.height
                    )
                } else {
                    format!(
                        "The avatar is rendered at {rw} × {rh} and upscaled to {} × {}. The preview, the OBS \
                         window and the Snapera Camera all still get the full {} × {}.",
                        output.width, output.height, output.width, output.height
                    )
                })
                .color(l.text_faint)
                .small(),
            );
            row(ui, l, "Right now", |ui| {
                ui.label(
                    RichText::new(format!(
                        "{:.1} ms per frame · tracking {:.1} ms at {:.0} fps",
                        info.frame_ms, info.tracking_ms, info.tracking_fps
                    ))
                    .color(l.text_faint)
                    .small(),
                );
            });
        },
    );


    let mut reset = false;
    card(
        ui,
        l,
        "Quality",
        |ui| reset = reset_link(ui, l),
        |ui| {
            row(ui, l, "Resolution", |ui| {
                let current = OUTPUT_SIZES
                    .iter()
                    .find(|(w, h, _)| (*w, *h) == (output.width, output.height))
                    .map_or_else(
                        || format!("{} × {}", output.width, output.height),
                        |(_, _, n)| (*n).to_owned(),
                    );
                egui::ComboBox::from_id_salt("output_size")
                    .width(ui.available_width())
                    .selected_text(current)
                    .show_ui(ui, |ui| {
                        for (w, h, name) in OUTPUT_SIZES {
                            if ui
                                .selectable_label((output.width, output.height) == (w, h), name)
                                .clicked()
                            {
                                output.width = w;
                                output.height = h;
                            }
                        }
                    });
            });
            row(ui, l, "Custom size", |ui| {
                ui.add(
                    egui::DragValue::new(&mut output.width)
                        .range(320..=7680)
                        .suffix(" w"),
                );
                ui.add(
                    egui::DragValue::new(&mut output.height)
                        .range(240..=4320)
                        .suffix(" h"),
                );
            });
            let mut fps = output.fps_cap as f32;
            if slider_row(ui, l, "Frame cap", &mut fps, 15.0..=144.0, " fps", 0).changed() {
                output.fps_cap = fps.round() as u32;
            }
            row(ui, l, "Anti-aliasing", |ui| {
                segmented(
                    ui,
                    l,
                    &mut output.msaa,
                    &[(1, "Off"), (2, "2×"), (4, "4×"), (8, "8×")],
                );
            });
            row(ui, l, "V-sync", |ui| toggle(ui, l, &mut output.vsync));
            row(ui, l, "Shadows", |ui| toggle(ui, l, &mut output.shadows));
        },
    );
    if reset {
        // (The camera, lights and background are the scene's: kept.)
        let look = crate::settings::SceneLook::of(output, "");
        *output = OutputSettings { raw_camera: output.raw_camera, ..OutputSettings::default() };
        look.apply(output, &mut String::new());
    }



    card(
        ui,
        l,
        "Capture in OBS",
        |_| {},
        |ui| {
            for (n, step) in [
                "Add a Window Capture source and pick the Snapera window.",
                "Press F1 (or the button at the top right) to show only the output.",
                "Right-click the source, Filters, add Chroma Key. Pick the key color \
                 that matches the background above.",
                "For Discord or Zoom, click Start Virtual Camera in OBS.",
            ]
            .iter()
            .enumerate()
            {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!("{}", n + 1))
                            .font(bold(l.text_size))
                            .color(l.accent),
                    );
                    ui.label(RichText::new(*step).color(l.text_dim));
                });
            }
            if primary_button(ui, l, "Show only the output now").clicked() {
                state.clean = true;
            }
        },
    );
}

// ---------------------------------------------------------------------------
// Style
// ---------------------------------------------------------------------------

/// The three online features, each with its switch, and one to turn them
/// all off. (In Settings and on the first-launch card.)
pub(super) fn online_choices(ui: &mut Ui, l: &Look, online: &mut crate::settings::OnlineSettings) {
    let choice = |ui: &mut Ui, on: &mut bool, name: &str, what: &str| {
        ui.horizontal(|ui| {
            toggle(ui, l, on);
            ui.vertical(|ui| {
                ui.label(RichText::new(name).color(l.text));
                ui.add(egui::Label::new(RichText::new(what).color(l.text_faint).small()).wrap());
            });
        });
        ui.add_space(4.0);
    };
    choice(ui, &mut online.browse, "Browse", "Search and download free avatars and props (Poly Haven, Poly Pizza, Open Source Avatars, VRoid Hub, Sketchfab, the Smithsonian).");
    choice(ui, &mut online.twitch, "Twitch", "Chat commands, channel points, follows, subs, raids and bits can change your scene, pose and props.");
    choice(ui, &mut online.youtube, "YouTube", "Chat commands, Super Chats and memberships can do the same.");
    choice(ui, &mut online.kick, "Kick", "Chat commands can do the same. No sign-in: Snapera listens to your channel's public chat.");
    choice(ui, &mut online.updates, "Check for updates", "Asks GitHub once at start whether there's a newer Snapera Live. Nothing is downloaded by itself.");
    ui.add_space(2.0);
    let mut offline = online.all_off();
    ui.horizontal(|ui| {
        if toggle(ui, l, &mut offline).changed() {
            (online.browse, online.twitch, online.youtube, online.kick, online.updates) = (!offline, !offline, !offline, !offline, !offline);
        }
        ui.vertical(|ui| {
            ui.label(RichText::new("Turn all online features off").color(l.text));
            ui.add(
                egui::Label::new(
                    RichText::new("Snapera Live then never uses the internet. Tracking, your avatar and the output always work offline.")
                        .color(l.text_faint)
                        .small(),
                )
                .wrap(),
            );
        });
    });
}

/// In place of a section whose feature is switched off.
fn switched_off(ui: &mut Ui, l: &Look, name: &str, state: &mut PanelState) {
    card(
        ui,
        l,
        &format!("{name} is switched off"),
        |_| {},
        |ui| {
            ui.add(
                egui::Label::new(
                    RichText::new(format!("{name} uses the internet, and it's turned off in Settings. Nothing is sent or fetched for it."))
                        .color(l.text_dim),
                )
                .wrap(),
            );
            ui.add_space(6.0);
            if button(ui, l, "Open Settings").clicked() {
                state.section = Section::Settings;
            }
        },
    );
}

/// Settings: what may go online, the sign-ins, the app's folders, the look.
fn settings_section(ui: &mut Ui, l: &Look, settings: &mut Settings, state: &mut PanelState, info: &PanelInfo, actions: &mut Vec<Action>) {
    card(ui, l, "Online features", |_| {}, |ui| online_choices(ui, l, &mut settings.online));
    ui.add_space(10.0);

    let online = settings.online;
    if !online.all_off() {
        section_title(ui, l, "Sign-ins");
        if online.twitch {
            ui.label(RichText::new("Twitch").color(l.text_dim).small());
            twitch_card(ui, l, settings, info, actions);
            ui.add_space(8.0);
        }
        if online.youtube {
            ui.label(RichText::new("YouTube").color(l.text_dim).small());
            youtube_card(ui, l, settings, info, actions);
            ui.add_space(8.0);
        }
        if online.browse {
            super::browse::all_accounts_card(ui, l, &mut state.browse, info, actions);
            ui.add_space(8.0);
        }
    }

    card(ui, l, "Collision", |_| {}, |ui| {
        let choice = |ui: &mut Ui, on: &mut bool, name: &str, what: &str| {
            ui.horizontal(|ui| {
                toggle(ui, l, on);
                ui.vertical(|ui| {
                    ui.label(RichText::new(name).color(l.text));
                    ui.add(egui::Label::new(RichText::new(what).color(l.text_faint).small()).wrap());
                });
            });
            ui.add_space(4.0);
        };
        let c = &mut settings.collision;
        choice(ui, &mut c.worn, "Worn props stop at props", "Headphones, hats and the like don't pass through your desk or monitor as you lean and turn. Barely limits your movement.");
        choice(ui, &mut c.body, "Head and body stop at props", "The avatar itself stops too. With an avatar posed right up against its desk this takes away a lot of its movement.");
        choice(ui, &mut c.arms, "Arms and hands avoid props", "Elbows swing round props, and a hand the camera moves is pushed out of them. Can move hands away from where yours are.");
        choice(ui, &mut c.arms_body, "Arms avoid the avatar's body", "Elbows and forearms swing out of the avatar's own body. Best left off for very round avatars.");
    });
    ui.add_space(10.0);

    card(
        ui,
        l,
        "This app",
        |ui| {
            ui.label(RichText::new(format!("Snapera Live {}", info.version)).color(l.text_faint).small());
        },
        |ui| {
            ui.horizontal_wrapped(|ui| {
                if button(ui, l, "Open your library folder").clicked() {
                    actions.push(Action::OpenAssetsFolder);
                }
                if button(ui, l, "Open the logs folder").clicked() {
                    actions.push(Action::OpenLogsFolder);
                }
                if button(ui, l, "Run setup again")
                    .on_hover_text("The first-launch setup: camera, microphone, output, look, online features, avatar")
                    .clicked()
                {
                    state.wizard = Some(super::wizard::Page::Welcome);
                }
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                use crate::updates::State;
                let state = crate::updates::state();
                if settings.online.updates {
                    if ui.add_enabled(state != State::Checking, egui::Button::new("Check for updates")).clicked() {
                        actions.push(Action::CheckForUpdates);
                    }
                    match &state {
                        State::NotChecked => {}
                        State::Checking => {
                            ui.label(RichText::new("Checking…").color(l.text_faint).small());
                        }
                        State::UpToDate => {
                            ui.label(RichText::new("You have the latest version.").color(l.good).small());
                        }
                        State::Newer(version, page) => {
                            ui.label(RichText::new(format!("Snapera Live {version} is out.")).color(l.accent).small());
                            if button(ui, l, "Get it").clicked() {
                                actions.push(Action::BrowseOpen(page.clone()));
                            }
                        }
                        State::Failed(why) => {
                            ui.label(RichText::new(format!("Couldn't check: {why}")).color(l.warn).small());
                        }
                    }
                } else {
                    ui.label(RichText::new("Checking for updates is switched off above.").color(l.text_faint).small());
                }
            });
            ui.add(
                egui::Label::new(
                    RichText::new("Avatars, props and scenes are in Documents\\Snapera. If something goes wrong, send snapera-live.log from the logs folder with your report.")
                        .color(l.text_faint)
                        .small(),
                )
                .wrap(),
            );
        },
    );
    ui.add_space(10.0);

    section_title(ui, l, "Look");
    style_section(ui, l, &mut settings.theme, state);
}

fn style_section(ui: &mut Ui, l: &Look, theme: &mut ThemeSettings, state: &mut PanelState) {
    let mut reset = false;
    card(
        ui,
        l,
        "Appearance",
        |ui| reset = reset_link(ui, l),
        |ui| {
            row(ui, l, "Mode", |ui| {
                segmented(
                    ui,
                    l,
                    &mut theme.mode,
                    &[(ThemeMode::Dark, "Dark"), (ThemeMode::Light, "Light")],
                );
            });
            row(ui, l, "Accent", |ui| {
                for (color, name) in ACCENTS {
                    if swatch(ui, l, color, theme.accent == color, name).clicked() {
                        theme.accent = color;
                    }
                }
            });
            color_row(
                ui,
                l,
                "Custom accent",
                &mut theme.accent,
                state.hex("accent"),
                false,
            );
        },
    );
    if reset {
        let mode = theme.mode;
        *theme = ThemeSettings {
            mode,
            ..ThemeSettings::default()
        };
    }

    let mut reset = false;
    let mode_name = match theme.mode {
        ThemeMode::Dark => "Dark mode colors",
        ThemeMode::Light => "Light mode colors",
    };
    card(
        ui,
        l,
        mode_name,
        |ui| reset = reset_link(ui, l),
        |ui| {
            let palette = theme.palette_mut();
            color_row(
                ui,
                l,
                "Background",
                &mut palette.background,
                state.hex("bg"),
                false,
            );
            color_row(
                ui,
                l,
                "Glass tint",
                &mut palette.surface,
                state.hex("surface"),
                false,
            );
            color_row(ui, l, "Text", &mut palette.text, state.hex("text"), false);
        },
    );
    if reset {
        *theme.palette_mut() = match theme.mode {
            ThemeMode::Dark => Palette::DARK,
            ThemeMode::Light => Palette::LIGHT,
        };
    }

    card(
        ui,
        l,
        "Shape & feel",
        |_| {},
        |ui| {
            slider_row(
                ui,
                l,
                "Panel corners",
                &mut theme.panel_radius,
                0.0..=28.0,
                "",
                0,
            );
            slider_row(
                ui,
                l,
                "Control corners",
                &mut theme.control_radius,
                0.0..=20.0,
                "",
                0,
            );
            slider_row(
                ui,
                l,
                "Glass opacity",
                &mut theme.glass_opacity,
                0.0..=1.0,
                "",
                2,
            );
            slider_row(ui, l, "Glow", &mut theme.glow, 0.0..=1.0, "", 2);
            slider_row(ui, l, "Density", &mut theme.density, 0.7..=1.4, "", 2);
            slider_row(
                ui,
                l,
                "Text size",
                &mut theme.text_size,
                11.0..=18.0,
                " pt",
                0,
            );
        },
    );

    card(
        ui,
        l,
        "Scale",
        |_| {},
        |ui| {
            row(ui, l, "Follow window", |ui| {
                toggle(ui, l, &mut theme.scale_with_window);
                ui.label(
                    RichText::new("Grow and shrink with the window size")
                        .color(l.text_faint)
                        .small(),
                );
            });
            // Apply when the slider is let go: the interface resizes under
            // the pointer otherwise.
            let mut value = state.pending_scale.unwrap_or(theme.ui_scale);
            let response = slider_row(ui, l, "Interface scale", &mut value, 0.5..=2.5, "×", 2);
            if response.dragged() {
                state.pending_scale = Some(value);
            } else if response.changed() || state.pending_scale.is_some() {
                theme.ui_scale = value;
                state.pending_scale = None;
            }
            ui.label(
                RichText::new(
                    "Tip: Ctrl + scroll or Ctrl + plus / minus also work. Ctrl + 0 resets.",
                )
                .color(l.text_faint)
                .small(),
            );
        },
    );
}

// ---------------------------------------------------------------------------
// Face cutouts
// ---------------------------------------------------------------------------

/// Show switch and sizes, for the Tracking section.
fn cutout_size_rows(ui: &mut Ui, l: &Look, c: &mut crate::settings::CutoutSettings) {
    row(ui, l, "Show", |ui| {
        toggle(ui, l, &mut c.enabled);
        ui.label(
            RichText::new("More options under Face cutouts")
                .color(l.text_faint)
                .small(),
        );
    });
    if c.auto_place {
        slider_row(ui, l, "Eye size", &mut c.eye_scale, 0.2..=6.0, "×", 2);
        slider_row(ui, l, "Mouth size", &mut c.mouth_scale, 0.2..=6.0, "×", 2);
    } else {
        slider_row(ui, l, "Eye size", &mut c.eye_size, 0.005..=0.6, " m", 3);
        slider_row(ui, l, "Mouth size", &mut c.mouth_size, 0.005..=0.8, " m", 3);
    }
}

/// Manual cutout positions, relative to the head bone.
fn manual_cutouts(ui: &mut Ui, l: &Look, c: &mut crate::settings::CutoutSettings) {
    let mut reset = false;
    card(
        ui,
        l,
        "Eyes",
        |ui| reset = reset_link(ui, l),
        |ui| {
            slider_row(ui, l, "Spacing", &mut c.eye_spacing, 0.0..=0.5, " m", 3);
            slider_row(ui, l, "Height", &mut c.eye_height, -0.5..=1.0, " m", 3);
            slider_row(ui, l, "Forward", &mut c.eye_forward, -0.5..=1.0, " m", 3);
            slider_row(ui, l, "Size", &mut c.eye_size, 0.005..=0.6, " m", 3);
        },
    );
    if reset {
        let d = crate::settings::CutoutSettings::default();
        c.eye_spacing = d.eye_spacing;
        c.eye_height = d.eye_height;
        c.eye_forward = d.eye_forward;
        c.eye_size = d.eye_size;
    }

    let mut reset = false;
    card(
        ui,
        l,
        "Mouth",
        |ui| reset = reset_link(ui, l),
        |ui| {
            slider_row(ui, l, "Height", &mut c.mouth_height, -0.5..=1.0, " m", 3);
            slider_row(ui, l, "Forward", &mut c.mouth_forward, -0.5..=1.0, " m", 3);
            slider_row(ui, l, "Size", &mut c.mouth_size, 0.005..=0.8, " m", 3);
        },
    );
    if reset {
        let d = crate::settings::CutoutSettings::default();
        c.mouth_height = d.mouth_height;
        c.mouth_forward = d.mouth_forward;
        c.mouth_size = d.mouth_size;
    }
}

/// Calibrate's button, or what to do while it runs, and what came of it.
fn calibrate_row(ui: &mut Ui, l: &Look, kind: crate::calibrate::Kind, info: &PanelInfo, actions: &mut Vec<Action>, about: &str) {
    row(ui, l, "Calibrate", |ui| match info.calibrating {
        Some((running, text, done)) if running == kind => {
            ui.vertical(|ui| {
                ui.label(RichText::new(text).color(l.accent));
                let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width().min(220.0), 4.0), Sense::hover());
                ui.painter().rect_filled(rect, radius(2.0), l.control_hover);
                let mut filled = rect;
                filled.set_width(rect.width() * done.clamp(0.0, 1.0));
                ui.painter().rect_filled(filled, radius(2.0), l.accent);
                ui.ctx().request_repaint();
                if button(ui, l, "Stop").clicked() {
                    actions.push(Action::CalibrateStop);
                }
            });
        }
        Some(_) => {
            ui.label(RichText::new("Another calibration is running").color(l.text_faint).small());
        }
        None => {
            if button(ui, l, "Calibrate").clicked() {
                actions.push(Action::Calibrate(kind));
            }
            let text = match &info.calibrated {
                Some((done, text)) if *done == kind => text.as_str(),
                _ => about,
            };
            ui.label(RichText::new(text).color(l.text_faint).small());
        }
    });
}

fn cutouts_section(ui: &mut Ui, l: &Look, settings: &mut Settings, info: &PanelInfo, actions: &mut Vec<Action>) {
    let tracking_on = settings.tracking.enabled && !settings.camera.off;
    let c = &mut settings.cutouts;
    card(
        ui,
        l,
        "Face cutouts",
        |_| {},
        |ui| {
            row(ui, l, "Show", |ui| {
                toggle(ui, l, &mut c.enabled);
                let (dot, note) = if !tracking_on {
                    (l.warn, "Needs the camera and face tracking on")
                } else if !info.tracking {
                    (l.warn, "Waiting for your face")
                } else {
                    (l.good, "Your face is found")
                };
                ui.painter().circle_filled(
                    ui.cursor().min + Vec2::new(4.0, ui.spacing().interact_size.y / 2.0),
                    3.5,
                    dot,
                );
                ui.add_space(12.0);
                ui.label(RichText::new(note).color(l.text_faint).small());
            });
            row(ui, l, "Eyes", |ui| toggle(ui, l, &mut c.eyes));
            row(ui, l, "Mouth", |ui| toggle(ui, l, &mut c.mouth));
            row(ui, l, "Hide avatar's", |ui| {
                toggle(ui, l, &mut c.hide_avatar_features);
                ui.label(
                    RichText::new("Hide the avatar's own eyes and mouth under the cutouts")
                        .color(l.text_faint)
                        .small(),
                );
            });
            // Live crops from the camera, so you can see what is cut out.
            if c.enabled {
                row(ui, l, "From camera", |ui| {
                    match info.cutout_previews {
                        Some(previews) if info.tracking => {
                            let h = l.text_size * 3.2;
                            for (texture, size) in previews {
                                let w = h * size.x / size.y.max(1.0);
                                let (rect, _) =
                                    ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
                                // Checkerboard-ish base so soft edges read.
                                ui.painter().rect_filled(rect, radius(6.0), l.control_hover);
                                ui.put(
                                    rect,
                                    egui::Image::new(egui::load::SizedTexture::new(
                                        texture,
                                        rect.size(),
                                    ))
                                    .corner_radius(radius(6.0)),
                                );
                            }
                        }
                        _ => {
                            ui.label(
                                RichText::new("Appears once your face is found")
                                    .color(l.text_faint)
                                    .small(),
                            );
                        }
                    }
                });
                calibrate_row(
                    ui,
                    l,
                    crate::calibrate::Kind::Face,
                    info,
                    actions,
                    "Centres the cutouts on your eyes and mouth and evens the eyes out: look straight at the camera for a few seconds",
                );
            }
        },
    );

    card(
        ui,
        l,
        "Placement",
        |_| {},
        |ui| {
            row(ui, l, "Mode", |ui| {
                segmented(
                    ui,
                    l,
                    &mut c.auto_place,
                    &[(true, "On the avatar's face"), (false, "Manual")],
                );
            });
            if c.auto_place {
                row(ui, l, "Avatar face", |ui| {
                    ui.label(
                        RichText::new(if info.cutout_status.is_empty() {
                            "Looked for when face cutouts are turned on"
                        } else {
                            info.cutout_status
                        })
                            .color(l.text_faint)
                            .small(),
                    );
                });
            }
        },
    );

    if c.auto_place {
        let mut reset = false;
        card(
            ui,
            l,
            "Fine-tune",
            |ui| reset = reset_link(ui, l),
            |ui| {
                vec3_row(ui, l, "Eyes move", &mut c.eye_nudge, 0.001, " m", 3);
                slider_row(ui, l, "Eye size", &mut c.eye_scale, 0.2..=6.0, "×", 2);
                vec3_row(ui, l, "Mouth move", &mut c.mouth_nudge, 0.001, " m", 3);
                slider_row(ui, l, "Mouth size", &mut c.mouth_scale, 0.2..=6.0, "×", 2);
                ui.label(
                    RichText::new(
                        "X moves the eyes apart (or the mouth sideways), Y up, Z forward.",
                    )
                    .color(l.text_faint)
                    .small(),
                );
            },
        );
        if reset {
            c.eye_nudge = [0.0; 3];
            c.eye_scale = 1.0;
            c.mouth_nudge = [0.0; 3];
            c.mouth_scale = 1.0;
        }
    } else {
        manual_cutouts(ui, l, c);
    }

    let mut reset = false;
    card(
        ui,
        l,
        "Line up on your face",
        |ui| reset = reset_link(ui, l),
        |ui| {
            slider_row(ui, l, "Eyes inward", &mut c.eye_shift[0], -0.3..=0.3, "", 2);
            slider_row(ui, l, "Eyes up", &mut c.eye_shift[1], -0.3..=0.3, "", 2);
            slider_row(ui, l, "Mouth up", &mut c.mouth_shift, -0.4..=0.4, "", 2);
            ui.label(
                RichText::new(
                    "Moves what's cut out of the camera picture, so your eyes and mouth sit in the middle of \
                     their cutouts (watch \"From camera\" above). Calibrate does most of this by itself.",
                )
                .color(l.text_faint)
                .small(),
            );
        },
    );
    if reset {
        c.fit = crate::settings::CutoutFit::default();
        c.eye_shift = [0.0; 2];
        c.mouth_shift = 0.0;
    }

    card(
        ui,
        l,
        "Look",
        |_| {},
        |ui| {
            slider_row(ui, l, "Soft edges", &mut c.feather, 0.0..=1.0, "", 2);
            slider_row(ui, l, "Include around", &mut c.zoom, 0.7..=2.0, "×", 2);
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_scene_takes_what_is_ticked() {
        use crate::settings::AvatarPlacement;
        let prop = |id, name: &str| PropSettings {
            id,
            name: name.into(),
            ..PropSettings::default()
        };
        let here = AvatarPlacement { position: [0.3, 0.0, 0.0], scale: 1.2, yaw: 10.0 };
        let mut a = SceneSource::new("A".into(), Some(here), vec![prop(4, "desk"), prop(9, "mug")]);
        let mut b = SceneSource::new("B".into(), None, vec![prop(4, "hat")]);
        // Nothing ticked: empty, avatar to the middle.
        let mut draft = NewSceneDraft {
            sources: vec![a.clone(), b.clone()],
        };
        assert_eq!(draft.picked(), NewScene::default());

        a.take = vec![false, true];
        a.take_avatar = true;
        b.take = vec![true];
        draft.sources = vec![a, b];
        let new = draft.picked();
        assert_eq!(new.avatar, Some(here));
        let names: Vec<_> = new.props.iter().map(|p| (p.id, p.name.as_str())).collect();
        // Ids renumbered, so props from different scenes don't clash.
        assert_eq!(names, vec![(1, "mug"), (2, "hat")]);
        assert_eq!((new.pose, new.hidden_limbs), (None, None));
    }

    #[test]
    fn new_scene_can_take_a_whole_scene() {
        let hat = PropSettings {
            id: 7,
            name: "hat".into(),
            visible: false,
            position: [0.1, 0.2, 0.3],
            ..PropSettings::default()
        };
        let here = crate::settings::AvatarPlacement { position: [0.3, 0.0, 0.0], scale: 1.2, yaw: 10.0 };
        let pose = PoseSettings {
            lean: 12.0,
            ..Default::default()
        };
        let mut a = SceneSource::new("A".into(), Some(here), vec![hat.clone()])
            .with(Some(pose.clone()), vec!["leftFoot".into()]);
        a.take_all(true);
        // Another scene with other things ticked first: the first ticked wins
        // for the one-of-a-kind parts, and the picker unticks the rest.
        let new = NewSceneDraft { sources: vec![a.clone()] }.picked();
        assert_eq!(new.avatar, Some(here));
        assert_eq!(new.pose, Some(pose));
        assert_eq!(new.hidden_limbs, Some(vec!["leftFoot".to_owned()]));
        // The prop keeps where it is and that it's hidden.
        assert_eq!((new.props[0].position, new.props[0].visible), (hat.position, false));
        assert!(!new.is_empty());
        // A scene without a saved pose or hidden parts has none to tick.
        let mut bare = SceneSource::new("B".into(), None, vec![hat]);
        bare.take_all(true);
        assert!(!bare.take_avatar && !bare.take_pose && !bare.take_hidden && bare.take[0]);
        a.take_all(false);
        assert!(NewSceneDraft { sources: vec![a] }.picked().is_empty());
    }

    fn pass(ctx: &Context, f: impl FnMut(&Context)) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                Vec2::new(1100.0, 760.0),
            )),
            ..Default::default()
        };
        let _ = ctx.run(input, f);
    }

    /// The app installs fonts in one pass and draws from the next one; every
    /// section must then draw without panicking (e.g. on a missing font).
    #[test]
    fn every_section_draws_after_fonts_are_installed() {
        let ctx = Context::default();
        pass(&ctx, theme::install_fonts);
        let mut settings = Settings::default();
        settings.props.push(PropSettings {
            id: 1,
            name: "Desk".into(),
            file: "props/desk.glb".into(),
            ..PropSettings::default()
        });
        let bones = vec!["Head".to_owned(), "LeftUpperArm".to_owned()];
        for (section, _) in Section::ALL {
            for mode in [ThemeMode::Dark, ThemeMode::Light] {
                settings.theme.mode = mode;
                let mut state = PanelState {
                    section,
                    ..PanelState::default()
                };
                let info = PanelInfo {
                    bones: &bones,
                    ..PanelInfo::default()
                };
                pass(&ctx, |ctx| {
                    draw(ctx, &mut settings, &mut state, &info);
                });
            }
        }
    }

    #[test]
    fn an_arrow_moves_the_prop_along_its_axis_only() {
        // One unit of the setting moves it 100 points to the right.
        let per_unit = Vec2::new(100.0, 0.0);
        assert!((along_axis(Vec2::new(50.0, 0.0), per_unit) - 0.5).abs() < 1e-6);
        assert!((along_axis(Vec2::new(-20.0, 0.0), per_unit) + 0.2).abs() < 1e-6);
        // Sideways to the arrow: nothing.
        assert_eq!(along_axis(Vec2::new(0.0, 80.0), per_unit), 0.0);
        // An axis pointing at the camera can't be dragged.
        assert_eq!(along_axis(Vec2::new(50.0, 0.0), Vec2::new(0.5, 0.2)), 0.0);
    }

    #[test]
    fn a_circle_turns_the_way_the_mouse_goes() {
        let c = egui::pos2(100.0, 100.0);
        // From the right of the center up to above it: counterclockwise as
        // seen (the screen's y runs downward), a quarter turn.
        let quarter = turn_around(c, egui::pos2(150.0, 100.0), egui::pos2(100.0, 50.0), 1.0);
        assert!((quarter - std::f32::consts::FRAC_PI_2).abs() < 1e-5, "{quarter}");
        // The same move about an axis pointing away turns the other way.
        let away = turn_around(c, egui::pos2(150.0, 100.0), egui::pos2(100.0, 50.0), -1.0);
        assert!((away + quarter).abs() < 1e-5);
        // At the center there's no direction to go by.
        assert_eq!(turn_around(c, c, egui::pos2(100.0, 50.0), 1.0), 0.0);
    }

    #[test]
    fn a_new_scene_keeps_props_on_their_props() {
        let prop = |id, on: Option<u64>| PropSettings {
            id,
            mode: if on.is_some() { PropMode::OnProp } else { PropMode::Static },
            on_prop: on.unwrap_or(0),
            ..Default::default()
        };
        let draft = NewSceneDraft {
            sources: vec![SceneSource {
                take: vec![true, true, false],
                ..SceneSource::new(String::new(), None, vec![prop(7, None), prop(8, Some(7)), prop(9, Some(7))])
            }],
        };
        let props = draft.picked().props;
        assert_eq!(props.iter().map(|p| (p.id, p.mode, p.on_prop)).collect::<Vec<_>>(), [(1, PropMode::Static, 0), (2, PropMode::OnProp, 1)]);
        // Without what it sat on, it's just in the scene.
        let draft = NewSceneDraft {
            sources: vec![SceneSource {
                take: vec![false, true],
                ..SceneSource::new(String::new(), None, vec![prop(7, None), prop(8, Some(7))])
            }],
        };
        assert_eq!(draft.picked().props[0].mode, PropMode::Static);
    }

    #[test]
    fn the_show_controls_button_fades_when_the_mouse_rests() {
        // There while the mouse moves over the window.
        assert_eq!(controls_button_alpha(0.0, true), 1.0);
        assert_eq!(controls_button_alpha(1.9, true), 1.0);
        // Fading, then gone: not in what OBS captures.
        let fading = controls_button_alpha(2.25, true);
        assert!(fading > 0.0 && fading < 1.0);
        assert_eq!(controls_button_alpha(3.0, true), 0.0);
        // Never while the mouse is somewhere else.
        assert_eq!(controls_button_alpha(0.0, false), 0.0);
    }

    #[test]
    fn prettifies_bone_names() {
        assert_eq!(pretty_bone("LeftUpperArm"), "Left upper arm");
        assert_eq!(pretty_bone("Head"), "Head");
    }
}
