//! The control panel's contents. Plain egui, no Bevy: it edits [`Settings`]
//! directly and returns [`Action`]s for things the app has to do itself.

use crate::props::PropGizmo;
use crate::settings::{AttachTarget, OutputTo, PoseSettings, PropMode, PropSettings, Settings, ThemeSettings};
use crate::ui::theme::{self, Look, radius, with_alpha};
use crate::ui::widgets::{button, card, primary_button};
use egui::{Context, RichText, ScrollArea, Sense, Ui, Vec2};
use std::collections::HashMap;
use crate::ui::frame::{choose_character, column_handle, handle_zoom_keys, nav, top_bar};
use crate::ui::pages::cutouts::cutouts_section;
use crate::ui::preview::{camera_reminder, clean_output, dlss_help, output_card};
pub(crate) use crate::ui::pages::avatar::pretty_bone;
pub(crate) use crate::ui::pages::settings::online_choices;
pub(crate) use crate::ui::pages::triggers::stream_deck_rows;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Section {
    /// Getting set up, and what's in use right now.
    #[default]
    Home,
    /// The avatar: which one, its parts, face shapes, pose and animations.
    Avatar,
    /// Scenes, props, and the camera, light and background.
    Scene,
    /// Finding avatars and props on websites.
    Find,
    /// The webcam, and following your face, voice, hands and body.
    Body,
    Cutouts,
    /// Where the output goes, and how good and fast it is.
    Output,
    Triggers,
    /// The app, what may go online, sign-ins and the look.
    Settings,
}

impl Section {
    /// Every page, in menu order.
    pub(crate) const EVERY: [Self; 9] = [
        Self::Home,
        Self::Avatar,
        Self::Scene,
        Self::Find,
        Self::Body,
        Self::Cutouts,
        Self::Output,
        Self::Triggers,
        Self::Settings,
    ];

    /// The menu: groups with their headings. The last group sits at the
    /// bottom of the menu.
    pub(crate) const GROUPS: [(Option<&'static str>, &'static [Section]); 5] = [
        (None, &[Self::Home]),
        (Some("Your avatar"), &[Self::Avatar, Self::Scene, Self::Find]),
        (Some("Tracking"), &[Self::Body, Self::Cutouts]),
        (Some("Streaming"), &[Self::Output, Self::Triggers]),
        (None, &[Self::Settings]),
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Home => "Home",
            Self::Avatar => "Avatar",
            Self::Scene => "Scene and props",
            Self::Find => "Find more",
            Self::Body => "Face and body",
            Self::Cutouts => "Face cutouts",
            Self::Output => "Output",
            Self::Triggers => "Triggers",
            Self::Settings => "Settings",
        }
    }

    pub(crate) fn icon(self) -> snapera_shared::look::icons::Icon {
        use snapera_shared::look::icons::Icon;
        match self {
            Self::Home => Icon::Home,
            Self::Avatar => Icon::Avatar,
            Self::Scene => Icon::Scene,
            Self::Find => Icon::Find,
            Self::Body => Icon::Face,
            Self::Cutouts => Icon::Cutouts,
            Self::Output => Icon::Output,
            Self::Triggers => Icon::Triggers,
            Self::Settings => Icon::Settings,
        }
    }

    /// The page's name for saving it and for `SNAPERA_SECTION`.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Home => "home",
            Self::Avatar => "avatar",
            Self::Scene => "scene",
            Self::Find => "find",
            Self::Body => "body",
            Self::Cutouts => "cutouts",
            Self::Output => "output",
            Self::Triggers => "triggers",
            Self::Settings => "settings",
        }
    }

    /// A page by its name, today's or one from before the menu was regrouped.
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Some(match name.trim().to_ascii_lowercase().as_str() {
            "home" => Self::Home,
            "avatar" | "pose" => Self::Avatar,
            "scene" | "props" => Self::Scene,
            "find" | "browse" => Self::Find,
            // (The webcam moved here from the old Camera & output page.)
            "body" | "tracking" | "face" | "vr" | "camera" | "webcam" => Self::Body,
            "cutouts" => Self::Cutouts,
            "output" => Self::Output,
            "triggers" | "twitch" | "youtube" | "kick" => Self::Triggers,
            "settings" | "style" | "look" => Self::Settings,
            _ => return None,
        })
    }
}

/// A tab's list: its values and names, in order.
macro_rules! tabs {
    ($(#[$doc:meta])* $name:ident { $($variant:ident => $label:literal),+ $(,)? }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
        pub enum $name {
            #[default]
            $($variant),+
        }

        impl $name {
            pub(crate) const ALL: &'static [($name, &'static str)] = &[$(($name::$variant, $label)),+];
        }
    };
}

tabs!(
    /// The Avatar page's tabs.
    AvatarTab { Yours => "Your avatar", PartsFace => "Parts and face", PoseMoves => "Pose and moves" }
);
tabs!(
    /// The Scene and props page's tabs.
    SceneTab { Scene => "Scene", Props => "Props", CameraLight => "Camera and light" }
);
tabs!(
    /// The Face and body page's tabs.
    BodyTab { Face => "Face", Voice => "Voice", HandsBody => "Hands and body", PhoneVr => "Phone and VR" }
);
tabs!(
    /// The Triggers page's tabs.
    TriggersTab { Yours => "Your triggers", Connections => "Connections" }
);
tabs!(
    /// The Settings page's tabs.
    SettingsTab { General => "General", Accounts => "Accounts", Look => "Look" }
);

/// The tab open on each page that has tabs (not saved: each starts on its
/// first).
#[derive(Clone, Copy, Debug, Default)]
pub struct Tabs {
    pub avatar: AvatarTab,
    pub scene: SceneTab,
    pub body: BodyTab,
    pub triggers: TriggersTab,
    pub settings: SettingsTab,
}

impl Section {
    /// How many tabs the page has (1 for a page without tabs).
    pub(crate) fn tab_count(self) -> usize {
        match self {
            Self::Avatar => AvatarTab::ALL.len(),
            Self::Scene => SceneTab::ALL.len(),
            Self::Body => BodyTab::ALL.len(),
            Self::Triggers => TriggersTab::ALL.len(),
            Self::Settings => SettingsTab::ALL.len(),
            _ => 1,
        }
    }
}

impl PanelState {
    /// Opens the page's `index`th tab (pages without tabs ignore it).
    pub(crate) fn set_tab(&mut self, section: Section, index: usize) {
        fn pick<T: Copy>(all: &[(T, &str)], index: usize, tab: &mut T) {
            if let Some((t, _)) = all.get(index) {
                *tab = *t;
            }
        }
        match section {
            Section::Avatar => pick(AvatarTab::ALL, index, &mut self.tabs.avatar),
            Section::Scene => pick(SceneTab::ALL, index, &mut self.tabs.scene),
            Section::Body => pick(BodyTab::ALL, index, &mut self.tabs.body),
            Section::Triggers => pick(TriggersTab::ALL, index, &mut self.tabs.triggers),
            Section::Settings => pick(SettingsTab::ALL, index, &mut self.tabs.settings),
            _ => {}
        }
    }

    /// Whether the webcam's picture is on screen (it's only fetched then).
    pub(crate) fn shows_webcam(&self) -> bool {
        !self.clean
            && match self.wizard {
                Some(page) => page == super::wizard::Page::Camera,
                None => self.section == Section::Body,
            }
    }

    /// Whether the face-shape editor is on screen and open.
    pub(crate) fn edits_face(&self) -> bool {
        self.face_editor.open
            && self.section == Section::Avatar
            && self.tabs.avatar == AvatarTab::PartsFace
            && self.wizard.is_none()
    }

    /// The open tab's place on its page, for the screenshot tour.
    pub(crate) fn tab_index(&self, section: Section) -> usize {
        fn at<T: PartialEq>(all: &[(T, &str)], tab: &T) -> usize {
            all.iter().position(|(t, _)| t == tab).unwrap_or(0)
        }
        match section {
            Section::Avatar => at(AvatarTab::ALL, &self.tabs.avatar),
            Section::Scene => at(SceneTab::ALL, &self.tabs.scene),
            Section::Body => at(BodyTab::ALL, &self.tabs.body),
            Section::Triggers => at(TriggersTab::ALL, &self.tabs.triggers),
            Section::Settings => at(SettingsTab::ALL, &self.tabs.settings),
            _ => 0,
        }
    }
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
    /// Your face comes from a phone, VR or another program right now.
    pub other_face: bool,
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
    /// An avatar is in and standing there.
    pub avatar_loaded: bool,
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
    /// Snapera's icon, for the header.
    pub logo: Option<egui::TextureId>,
}

/// The microphone, for the voice lip sync card.
#[derive(Clone, Copy, Debug, Default)]
pub struct MicView<'a> {
    pub devices: &'a [String],
    pub status: &'a str,
    pub listening: bool,
    /// Not yet, on purpose: Snapera has only just started.
    pub waiting: bool,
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
    pub(crate) fn ticked(&self) -> usize {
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
    /// The page (and tab) being faded in, and when it opened (egui's clock).
    pub fade: (Option<(Section, usize)>, f64),
    /// The status button's box of details is open.
    pub status_open: bool,
    /// The tab open on each page.
    pub tabs: Tabs,
    /// Home shows its steps again after setup is done.
    pub show_steps: bool,
    /// The setup's page, while it's shown (first launch, or run again).
    pub wizard: Option<super::wizard::Page>,
    /// (A test's `SNAPERA_WIZARD` page has been set.)
    pub wizard_test_done: bool,
    /// Animations play on and on.
    pub loop_clips: bool,
    /// (Frames a test's `SNAPERA_SCROLL` has been held.)
    pub dev_scroll_frames: u32,
    /// A developer's tour of every section (see `devshot::tour`): which
    /// section, how far down, frames since it got there.
    pub dev_tour: (usize, f32, u32),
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
    pub(crate) fn hex(&mut self, key: &'static str) -> &mut String {
        self.hex.entry(key).or_default()
    }
}

pub(crate) const RESOLUTIONS: [(u32, u32, &str); 5] = [
    (640, 360, "640 × 360"),
    (640, 480, "640 × 480"),
    (1280, 720, "1280 × 720 (HD)"),
    (1920, 1080, "1920 × 1080 (Full HD)"),
    (3840, 2160, "3840 × 2160 (4K)"),
];

pub(crate) const OUTPUT_SIZES: [(u32, u32, &str); 7] = [
    (854, 480, "854 × 480"),
    (1280, 720, "1280 × 720"),
    (1920, 1080, "1920 × 1080"),
    (2560, 1440, "2560 × 1440"),
    (720, 1280, "720 × 1280 (vertical)"),
    (1080, 1920, "1080 × 1920 (vertical)"),
    (1080, 1080, "1080 × 1080 (square)"),
];

pub(crate) const KEY_COLORS: [([u8; 3], &str); 5] = [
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
        .show(ctx, |ui| {
            top_bar(ui, &l, settings, state, info);
        });
    // The page that's open is the one Snapera opens on next time.
    if settings.home.last_page != state.section.name() {
        settings.home.last_page = state.section.name().to_owned();
    }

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
        .exact_width((l.text_size * 13.4).round())
        .resizable(false)
        .show_separator_line(false)
        .frame(egui::Frame::NONE.inner_margin(egui::Margin {
            left: 14,
            right: 4,
            top: 4,
            bottom: 14,
        }))
        .show(ctx, |ui| nav(ui, &l, state));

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
            let mut area = ScrollArea::vertical().id_salt(("section", state.section as u8, state.tab_index(state.section))).auto_shrink([false; 2]);
            // (A test's `SNAPERA_SCROLL`: held for the first frames, while
            // the section finds its height.)
            if state.dev_scroll_frames < 90
                && let Some(y) = crate::devshot::start_scroll()
            {
                state.dev_scroll_frames += 1;
                area = area.vertical_scroll_offset(y);
            }
            let touring = crate::devshot::tour();
            if touring {
                let (at, y, _) = state.dev_tour;
                match crate::devshot::tour_steps().get(at) {
                    Some((section, tab)) => {
                        state.section = *section;
                        state.set_tab(*section, *tab);
                    }
                    None => crate::devshot::TOUR_DONE.store(true, std::sync::atomic::Ordering::Relaxed),
                }
                area = area.vertical_scroll_offset(y);
                ui.ctx().request_repaint();
            }
            // A new page fades in and slides up a little.
            let now = ui.input(|i| i.time);
            let page = (state.section, state.tab_index(state.section));
            if state.fade.0 != Some(page) {
                state.fade = (Some(page), now);
            }
            let fade = if l.motion > 0.0 { ((now - state.fade.1) / 0.15) as f32 } else { 1.0 }.clamp(0.0, 1.0);
            if fade < 1.0 {
                ui.ctx().request_repaint();
            }
            let shown = area.show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if fade < 1.0 {
                        ui.multiply_opacity(fade);
                        ui.add_space((1.0 - fade) * 6.0);
                    }
                    match state.section {
                        Section::Home => {
                            super::pages::home::show(ui, &l, settings, state, info, &mut actions);
                        }
                        Section::Avatar => super::pages::avatar::show(ui, &l, settings, state, info, &mut actions),
                        Section::Scene => super::pages::scene::show(ui, &l, settings, state, info, &mut actions),
                        Section::Body => super::pages::body::show(ui, &l, settings, state, info, &mut actions),
                        Section::Cutouts => cutouts_section(ui, &l, settings, info, &mut actions),
                        Section::Output => super::pages::output::show(ui, &l, settings, state, info, &mut actions),
                        Section::Find if !settings.online.browse => {
                            switched_off(ui, &l, "Find more", state);
                        }
                        Section::Triggers => super::pages::triggers::show(ui, &l, settings, state, info, &mut actions),
                        Section::Settings => super::pages::settings::show(ui, &l, settings, state, info, &mut actions),
                        Section::Find => super::browse::browse_section(ui, &l, &mut state.browse, &mut settings.browse, info, &mut actions),
                    }
                    ui.add_space(14.0);
                });
            if touring {
                let (section, tab) = (state.section, state.tab_index(state.section));
                let (at, y, frames) = &mut state.dev_tour;
                *frames += 1;
                if *frames == 40 {
                    let name = format!("tour-{at:02}-{section:?}-{tab}-{:04}.png", *y as u32);
                    *crate::devshot::TOUR_SHOT.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(name);
                }
                if *frames >= 55 {
                    let (seen, whole) = (shown.inner_rect.height(), shown.content_size.y);
                    *frames = 0;
                    // (At most five screens a section: Browse's list grows
                    // as it's scrolled.)
                    if *y + seen >= whole - 4.0 || *y > seen * 3.5 {
                        *at += 1;
                        *y = 0.0;
                    } else {
                        *y += seen * 0.85;
                    }
                }
            }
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
            if state.section == Section::Find {
                super::browse::preview_card(ui, &l, &mut state.browse, info, &mut actions);
            } else {
                output_card(ui, &l, settings, state, info);
            }
        });
    // What Home's checklist remembers: that the face was lined up (its
    // button, or the C key) while Snapera saw it, and that all is set up.
    let lined_up = actions.contains(&Action::Recalibrate)
        || (!ctx.wants_keyboard_input() && ctx.input(|i| i.key_pressed(egui::Key::C) && i.modifiers.is_none()));
    if lined_up && info.tracking {
        settings.home.face_calibrated = true;
    }
    if !settings.home.set_up && super::pages::home::ready(settings, info) {
        settings.home.set_up = true;
    }
    camera_reminder(ctx, &l, settings, state, info);
    dlss_help(ctx, &l, state, info, &mut actions);
    actions
}

/// What "Sign out" does, for the Twitch card.
pub(crate) const TWITCH_SIGN_OUT: &str = "Snapera forgets this channel. To use another account, sign out, then sign in again: \
                               Twitch approves whichever account your browser is signed in to there";

/// The live output beside the settings.
/// What a lock switch locks.
#[derive(Clone, Copy)]
pub(crate) enum Locks {
    Avatar,
    Scene,
    Camera,
}

pub(crate) const AXIS_COLORS: [egui::Color32; 3] = [
    egui::Color32::from_rgb(235, 80, 80),
    egui::Color32::from_rgb(90, 200, 90),
    egui::Color32::from_rgb(80, 140, 245),
];

/// Seconds the "show controls" button stays after the mouse last moved.
pub(crate) const CONTROLS_BUTTON_STAYS: f32 = 2.5;

/// Which files "+ Add" takes, and where to find them, under its card's title.
/// What avatars can be, in Live (it also takes rigged characters).
pub(crate) const AVATAR_FORMATS: &str = "VRM (.vrm), version 0.x or 1.0, or a character Snapera makes into one: rigged .glb, .fbx or .gltf with its files, an MMD model (.pmx), a Unity package (.unitypackage), or the .zip any of them came in";
pub(crate) const AVATAR_NOTE: &str = "VRoid Studio, VRoid Hub, Open Source Avatars and most VTuber avatar shops (BOOTH, Gumroad) offer VRM. \
A rigged .glb or .fbx character (Mixamo, Sketchfab, games) is made into a VRM when added: its bones and face shapes are found by their names. \
MMD models (.pmx) and Unity packages are made into one too; a package's Arktoon, lilToon or Poiyomi materials keep their toon shading. \
Blender files need exporting first (as .glb or .fbx).";

/// Which files can be added, folded away: most people never need it.
pub(crate) fn formats_note(ui: &mut Ui, l: &Look, detail: &str, formats: &str, about: &str) {
    use snapera_shared::look::widgets::{fold, note};
    fold(ui, l, ("formats", detail), "Which files work?", detail, |ui| {
        note(ui, l, formats);
        note(ui, l, about);
    });
}

/// A horizontal level bar, 0 to 1.
pub(crate) fn meter(ui: &mut Ui, l: &Look, value: f32) {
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

pub(crate) fn reset_link(ui: &mut Ui, l: &Look) -> bool {
    ui.add(
        egui::Label::new(RichText::new("Reset").color(l.text_faint).small()).sense(Sense::click()),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
    .clicked()
}

/// How small and how large a prop can be made (its file's size times this).
pub const PROP_SCALE: (f32, f32) = crate::settings::PROP_SCALE;

pub(crate) fn preview_image(ui: &mut Ui, l: &Look, mirror: bool, info: &PanelInfo) {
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
            ui.label(RichText::new("No picture from the webcam yet.").color(l.text_faint));
        }
    }
}

/// Loudness from -80 to 0 dB, with a line at the noise gate.
pub(crate) fn voice_meter(ui: &mut Ui, l: &Look, db: f32, gate_db: f32, open: bool) {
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

/// In place of a section whose feature is switched off.
pub(crate) fn switched_off(ui: &mut Ui, l: &Look, name: &str, state: &mut PanelState) {
    card(
        ui,
        l,
        &format!("{name} is switched off"),
        |_| {},
        |ui| {
            ui.add(
                egui::Label::new(
                    RichText::new(format!("{name} uses the internet, and you switched that off in Settings, under Online features."))
                        .color(l.text_dim),
                )
                .wrap(),
            );
            ui.add_space(6.0);
            if button(ui, l, "Open Settings").clicked() {
                state.section = Section::Settings;
                state.tabs.settings = SettingsTab::General;
            }
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{ThemeMode};
    use crate::ui::preview::{along_axis, controls_button_alpha, turn_around};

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
        // Every tab of every page, in both themes.
        for section in Section::EVERY {
            for tab in 0..section.tab_count() {
                for mode in [ThemeMode::Dark, ThemeMode::Light] {
                    settings.theme.mode = mode;
                    let mut state = PanelState {
                        section,
                        ..PanelState::default()
                    };
                    state.set_tab(section, tab);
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
    }

    #[test]
    fn the_webcam_is_fetched_only_where_its_picture_shows() {
        let at = |section| PanelState { section, ..PanelState::default() };
        assert!(at(Section::Body).shows_webcam());
        assert!(!at(Section::Output).shows_webcam());
        // The setup's webcam page shows it too, its other pages don't.
        use crate::ui::wizard::Page;
        assert!(PanelState { wizard: Some(Page::Camera), ..at(Section::Home) }.shows_webcam());
        assert!(!PanelState { wizard: Some(Page::Welcome), ..at(Section::Body) }.shows_webcam());
        assert!(!PanelState { clean: true, ..at(Section::Body) }.shows_webcam());
    }

    #[test]
    fn the_face_editor_works_only_on_its_own_tab() {
        let mut state = PanelState { section: Section::Avatar, ..PanelState::default() };
        state.face_editor.open = true;
        assert!(!state.edits_face());
        state.tabs.avatar = AvatarTab::PartsFace;
        assert!(state.edits_face());
        state.section = Section::Body;
        assert!(!state.edits_face());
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
        assert_eq!(pretty_bone("RightIndexDistal"), "Right index finger tip");
        assert_eq!(pretty_bone("LeftMiddleIntermediate"), "Left middle finger middle");
        assert_eq!(pretty_bone("LeftRingProximal"), "Left ring finger base");
        assert_eq!(pretty_bone("RightThumbDistal"), "Right thumb tip");
    }
}
