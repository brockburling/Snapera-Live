//! The app window: settings on the left, the live output on the right.
//!
//! F1 (or the "Hide controls" button) shows only the output, filling the
//! window, for capturing in OBS. The interface scales with the window size.
//!
//! `theme`, `widgets` (shared with Snapera Create) and `panel` are plain egui
//! code. This module connects them to the app, and to Snapera Create (see
//! `snapera_shared::link`).

pub mod bodymap;
pub mod browse;
pub mod faceshapes;
pub mod panel;
pub mod wizard;
pub use snapera_shared::look::{theme, widgets};

use snapera_shared::link;
use snapera_shared::paths::App as SnaperaApp;

use bevy::camera::ClearColorConfig;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy_egui::{
    EguiContext, EguiContextSettings, EguiGlobalSettings, EguiPlugin, EguiPrimaryContextPass,
    EguiTextureHandle, EguiUserTextures, PrimaryEguiContext,
};

use crate::capture::CaptureControl;
use crate::cutouts::{AvatarFace, CutoutTextures};
use crate::library::{self, Dialogs, Kind, Library};
use crate::output::{OutputImage, OutputStats};
use crate::persist::AppSettings;
use crate::preview::{Preview, PreviewWanted};
use crate::rig::{AvatarBones, FaceLevels, Tracking};
use crate::settings::{AvatarPlacement, Settings, ThemeSettings};
use panel::{Action, PanelInfo, PanelState, Section};

/// Window size (in logical pixels) at which the interface has scale 1.
const DESIGN_SIZE: Vec2 = Vec2::new(1600.0, 900.0);

pub struct UiPlugin;

impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(EguiPlugin::default());
        // We create the egui camera ourselves.
        app.world_mut()
            .resource_mut::<EguiGlobalSettings>()
            .auto_create_primary_context = false;
        app.init_resource::<Panel>()
            .init_resource::<Typing>()
            .add_systems(Startup, setup_ui_camera)
            .init_resource::<crate::output::OutputOnly>()
            .add_systems(Update, (toggle_controls_key, share_output_only, scale_ui))
            .add_systems(EguiPrimaryContextPass, draw_panel);
    }
}

#[derive(Resource, Default)]
struct Panel {
    state: PanelState,
    fonts_installed: bool,
    /// Snapera's icon, for the header.
    logo: Option<egui::TextureHandle>,
}

/// Draws the interface into the main window. The avatar itself is rendered
/// by the output camera into an image that the interface shows.
fn setup_ui_camera(mut commands: Commands) {
    commands.spawn((
        Camera2d,
        Camera {
            clear_color: ClearColorConfig::Custom(Color::BLACK),
            ..default()
        },
        PrimaryEguiContext,
    ));
    info!("Press F1 to hide the controls and show only the output (for OBS).");
}

fn toggle_controls_key(
    keys: Res<ButtonInput<KeyCode>>,
    typing: Res<Typing>,
    mut panel: ResMut<Panel>,
    mut settings: ResMut<AppSettings>,
) {
    if crate::shortcuts::recording() {
        return;
    }
    if keys.just_pressed(KeyCode::F1) {
        panel.state.clean = !panel.state.clean;
    }
    if keys.just_pressed(KeyCode::KeyH) && !typing.0 {
        settings.theme.show_shortcuts = !settings.theme.show_shortcuts;
    }
}

/// Tells the rest of the app when the controls are hidden (by F1 or the
/// button), so the Snapera Camera pauses while the window is the output.
fn share_output_only(panel: Res<Panel>, mut only: ResMut<crate::output::OutputOnly>) {
    let now = crate::output::OutputOnly(panel.state.clean);
    if *only != now {
        *only = now;
    }
}

/// What to say when Snapera Create couldn't be started: testers don't have
/// it yet.
fn create_missing(why: String) -> String {
    if why.contains("isn't installed") || why.contains("isn't built yet") {
        "Snapera Create is coming soon: it isn't part of this version yet.".to_owned()
    } else {
        why
    }
}

/// Interface zoom for a window of `size` logical pixels.
fn ui_zoom(theme: &ThemeSettings, size: Vec2) -> f32 {
    let base = theme.ui_scale.clamp(0.5, 2.5);
    if !theme.scale_with_window || size.x <= 0.0 || size.y <= 0.0 {
        return base;
    }
    let fit = (size.x / DESIGN_SIZE.x).min(size.y / DESIGN_SIZE.y);
    base * fit.clamp(0.7, 1.8)
}

fn scale_ui(
    settings: Res<AppSettings>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut contexts: Query<&mut EguiContextSettings, With<PrimaryEguiContext>>,
) {
    let Ok(window) = windows.single() else {
        return;
    };
    let zoom = ui_zoom(&settings.theme, Vec2::new(window.width(), window.height()));
    for mut context in &mut contexts {
        // Change in small steps only, so resizing doesn't re-layout constantly.
        if (context.scale_factor - zoom).abs() > 0.01 {
            context.scale_factor = zoom;
        }
    }
}

/// Read-only things the panel shows (grouped: a system takes at most 16 parameters).
#[derive(SystemParam)]
struct Sources<'w> {
    capture: Res<'w, CaptureControl>,
    tracking: Res<'w, Tracking>,
    stats: Res<'w, OutputStats>,
    bones: Res<'w, AvatarBones>,
    avatar_failed: Res<'w, crate::avatar::AvatarFailed>,
    preview: Res<'w, Preview>,
    output: Res<'w, OutputImage>,
    dialogs: Res<'w, Dialogs>,
    levels: Res<'w, FaceLevels>,
    face_shapes: Res<'w, crate::faceshapes::FaceShapes>,
    shape_preview: ResMut<'w, crate::faceshapes::ShapePreview>,
    face_test: ResMut<'w, crate::faceshapes::FaceTest>,
    control_problem: Res<'w, crate::shortcuts::ServerProblem>,
    backdrop_pick: Res<'w, crate::backdrop::BackdropPick>,
    backdrop_problem: Res<'w, crate::backdrop::BackdropProblem>,
    cutouts: Option<Res<'w, CutoutTextures>>,
    face: Res<'w, AvatarFace>,
    images: Res<'w, Assets<Image>>,
    vcam: Res<'w, crate::vcam::Vcam>,
    spout: Res<'w, crate::spout::Spout>,
    obs_plugin: Res<'w, crate::obs_plugin::ObsPlugin>,
    stream_deck: Res<'w, crate::streamdeck::StreamDeck>,
    advice: Res<'w, crate::advice::OutputAdvice>,
    mic: Res<'w, crate::mic::Mic>,
    upscale: Res<'w, crate::upscale::UpscaleInfo>,
}

/// What the panel writes back besides the settings (grouped, like `Sources`).
#[derive(SystemParam)]
struct Link<'w, 's> {
    typing: ResMut<'w, Typing>,
    wanted: ResMut<'w, PreviewWanted>,
    current: ResMut<'w, crate::avatar::CurrentAvatar>,
    time: Res<'w, Time>,
    prop_hover: Res<'w, crate::props::PropHover>,
    /// The scene as last saved or loaded (to tell if it changed).
    scene_saved: Local<'s, Option<SceneSnapshot>>,
    /// The avatar the scene on screen belongs to (each has its own).
    scene_avatar: Local<'s, String>,
    prop_hover_request: ResMut<'w, crate::props::PropHoverRequest>,
    gizmo: Res<'w, crate::props::PropGizmo>,
    gizmo_request: ResMut<'w, crate::props::PropGizmoRequest>,
    attach: ResMut<'w, crate::props::PropAttachRequest>,
    grip_fit: ResMut<'w, crate::grip::GripFit>,
    /// The props that were in the scene a moment ago, to select one that's
    /// just been added.
    known_props: Local<'s, Option<Vec<u64>>>,
    undo: Local<'s, Undo>,
    dlss_fetch: Res<'w, crate::dlss::LibraryFetch>,
    twitch: Res<'w, crate::twitch::Twitch>,
    youtube: Res<'w, crate::youtube::YouTube>,
    kick: Res<'w, crate::kick::Kick>,
    remote: Res<'w, crate::remote::Remote>,
    clips: Res<'w, crate::animation::Clips>,
    clip_playing: Res<'w, crate::animation::Playing>,
    clip_pick: Res<'w, crate::animation::ClipPick>,
    stream_events: Res<'w, crate::triggers::StreamEvents>,
    trigger_log: Res<'w, crate::triggers::TriggerLog>,
    calibration: ResMut<'w, crate::calibrate::Calibration>,
    scene_loading: Res<'w, crate::props::SceneLoading>,
    browse: Res<'w, crate::browse::Browse>,
    browse_preview: Res<'w, crate::browse_preview::BrowsePreview>,
    browse_preview_view: Option<Res<'w, crate::browse_preview::PreviewView>>,
    /// When the link with Snapera Create was last looked at, and whether
    /// Create was running then.
    create: Local<'s, (f64, bool)>,
}

/// What a scene holds, to tell when it has unsaved changes.
#[derive(Clone, Debug, PartialEq, Default)]
struct SceneSnapshot {
    props: Vec<crate::settings::PropSettings>,
    avatar: AvatarPlacement,
    hidden_limbs: Vec<String>,
    pose: crate::settings::PoseSettings,
    look: crate::settings::SceneLook,
}

/// The prop to select: one that's new while every prop from before is
/// still there (so not a whole scene swapped in). The last, of several.
fn just_added(known: &[u64], now: &[u64]) -> Option<u64> {
    if !known.iter().all(|id| now.contains(id)) {
        return None;
    }
    now.iter().rev().find(|id| !known.contains(id)).copied()
}

/// Edits to the scene, to step back through and forward again. An edit is
/// what changed until the scene was left alone for a moment, so a drag is
/// one step, not one per frame.
#[derive(Default)]
struct Undo {
    /// The scene as last settled.
    settled: Option<SceneSnapshot>,
    /// As it was a frame ago, and when it last changed.
    seen: Option<SceneSnapshot>,
    changed: f64,
    past: Vec<SceneSnapshot>,
    future: Vec<SceneSnapshot>,
}

impl Undo {
    /// How long the scene has to be left alone for an edit to be over.
    const SETTLE: f64 = 0.4;
    const KEPT: usize = 100;

    /// Takes in the scene as it is `now` (at `time`, seconds). `step` asks
    /// to go back (false) or forward (true): the scene to bring back is
    /// returned, if there is one.
    fn follow(&mut self, now: SceneSnapshot, time: f64, step: Option<bool>) -> Option<SceneSnapshot> {
        if self.seen.as_ref() != Some(&now) {
            self.seen = Some(now.clone());
            self.changed = time;
        }
        let Some(settled) = self.settled.clone() else {
            self.settled = Some(now);
            return None;
        };
        // An edit is over once left alone, or when a step is asked for.
        if settled != now && (time - self.changed >= Self::SETTLE || step.is_some()) {
            self.past.push(settled);
            if self.past.len() > Self::KEPT {
                self.past.remove(0);
            }
            self.future.clear();
            self.settled = Some(now.clone());
        }
        let forward = step?;
        let (from, to) = if forward { (&mut self.future, &mut self.past) } else { (&mut self.past, &mut self.future) };
        let scene = from.pop()?;
        to.push(self.settled.replace(scene.clone()).unwrap_or(now));
        self.seen = Some(scene.clone());
        Some(scene)
    }
}

impl SceneSnapshot {
    /// Puts the scene back as it was.
    fn restore(&self, settings: &mut Settings) {
        settings.props.clone_from(&self.props);
        settings.avatar.place(self.avatar);
        settings.scene.hidden_limbs.clone_from(&self.hidden_limbs);
        settings.pose.clone_from(&self.pose);
        self.look.apply_to(settings);
    }

    fn of(settings: &Settings) -> Self {
        Self {
            props: settings.props.clone(),
            avatar: settings.avatar.placement(),
            hidden_limbs: settings.scene.hidden_limbs.clone(),
            pose: settings.pose.clone(),
            look: crate::settings::SceneLook::of_settings(settings),
        }
    }

    /// The scene as it's saved now, to save it.
    fn to_saved(&self) -> library::SavedScene {
        library::SavedScene {
            props: self.props.clone(),
            avatar: Some(self.avatar),
            hidden_limbs: self.hidden_limbs.clone(),
            pose: Some(self.pose.clone()),
            look: Some(self.look.clone()),
        }
    }

    /// Nothing worth keeping: no props, avatar in the middle.
    fn is_blank(&self) -> bool {
        self.props.is_empty() && self.avatar == AvatarPlacement::NEUTRAL && self.hidden_limbs.is_empty()
    }
}

/// The current scene as its file has it (none if it was never saved).
fn saved_snapshot(library: &Library, settings: &Settings) -> Option<SceneSnapshot> {
    let name = &settings.scene.name;
    let entry = library
        .scenes_of(&settings.avatar.file)
        .iter()
        .find(|e| !name.is_empty() && e.name == *name)?;
    let scene = library::load_scene(&entry.file).ok()?;
    Some(SceneSnapshot {
        props: scene.props,
        avatar: scene.avatar.unwrap_or_else(|| settings.avatar.placement()),
        hidden_limbs: scene.hidden_limbs,
        pose: scene.pose.unwrap_or_else(|| settings.pose.clone()),
        // (A scene from before 1.8 has none: whatever's on now isn't a change.)
        look: scene.look.unwrap_or_else(|| crate::settings::SceneLook::of_settings(settings)),
    })
}

/// Puts a loaded scene on screen. Older scenes have no placement or pose:
/// those stay as they are.
pub(crate) fn apply_scene(settings: &mut Settings, scene: library::SavedScene, name: &str) {
    settings.props = scene.props;
    settings.scene.hidden_limbs = scene.hidden_limbs;
    if let Some(p) = scene.avatar {
        settings.avatar.place(p);
    }
    if let Some(pose) = scene.pose {
        settings.pose = pose;
    }
    if let Some(look) = scene.look {
        look.apply_to(settings);
    }
    settings.scene.name = name.to_owned();
}

/// True while a text box has the keyboard, so letter shortcuts stay quiet.
#[derive(Resource, Default)]
pub struct Typing(pub bool);

fn draw_panel(
    mut context: Single<&mut EguiContext, With<PrimaryEguiContext>>,
    mut settings: ResMut<AppSettings>,
    mut panel: ResMut<Panel>,
    mut library: ResMut<Library>,
    mut user_textures: ResMut<EguiUserTextures>,
    link: Link,
    sources: Sources,
) {
    let Link {
        mut typing,
        mut wanted,
        mut current,
        time,
        prop_hover,
        mut prop_hover_request,
        gizmo,
        mut gizmo_request,
        mut attach,
        mut grip_fit,
        mut known_props,
        mut undo,
        dlss_fetch,
        twitch,
        youtube,
        kick,
        remote,
        clips,
        clip_playing,
        clip_pick,
        stream_events,
        trigger_log,
        mut calibration,
        scene_loading,
        browse,
        browse_preview,
        browse_preview_view,
        mut scene_saved,
        mut scene_avatar,
        mut create,
    } = link;
    // Another avatar: its own scene, pose and placement come with it.
    if scene_avatar.is_empty() {
        scene_avatar.clone_from(&settings.avatar.file);
    } else if *scene_avatar != settings.avatar.file {
        let new = settings.avatar.file.clone();
        settings.swap_avatar_state(&scene_avatar, &new);
        *scene_avatar = new;
        panel.state.scene_name.clone_from(&settings.scene.name);
        panel.state.selected_prop = None;
        panel.state.new_scene = None;
        panel.state.confirm_scene = None;
        panel.state.rename_scene = None;
        panel.state.import_scene = None;
        // What its scene was when saved, to tell if it changed since.
        *scene_saved = saved_snapshot(&library, &settings);
        // (Its edits aren't this avatar's to undo.)
        *undo = Undo::default();
        *known_props = None;
    }
    // A prop just added (from the library, a file, or a copy) is the one to
    // edit.
    let ids: Vec<u64> = settings.props.iter().map(|p| p.id).collect();
    if let Some(added) = known_props.as_ref().and_then(|known| just_added(known, &ids)) {
        panel.state.selected_prop = Some(added);
    }
    *known_props = Some(ids);
    // Undo and redo of edits to the scene (Ctrl+Z; Ctrl+Y or Ctrl+Shift+Z),
    // unless a text field has the keyboard or the scene is locked.
    let ctx = context.get_mut();
    let (back, forward) = ctx.input(|i| {
        let z = i.modifiers.command && i.key_pressed(egui::Key::Z);
        (z && !i.modifiers.shift, (z && i.modifiers.shift) || (i.modifiers.command && i.key_pressed(egui::Key::Y)))
    });
    let free = !ctx.wants_keyboard_input() && !settings.scene.locked && !crate::shortcuts::recording();
    let step = match (back && free, forward && free) {
        (true, _) => Some(false),
        (_, true) => Some(true),
        _ => None,
    };
    if let Some(scene) = undo.follow(SceneSnapshot::of(&settings), time.elapsed_secs_f64(), step) {
        scene.restore(&mut settings);
    }
    let now = SceneSnapshot::of(&settings);
    let saved = scene_saved.get_or_insert_with(|| now.clone());
    let scene_dirty = !now.is_blank() && now != *saved;
    // Snapera Create: avatars it sends are shown right away (once a second,
    // say we're here, and see whether Create is).
    let seconds = time.elapsed_secs_f64();
    if seconds - create.0 > 1.0 {
        link::beat(SnaperaApp::Live);
        create.0 = seconds;
        create.1 = link::running(SnaperaApp::Create);
        if let Some(request) = link::take(SnaperaApp::Live)
            && !request.avatar.is_empty()
        {
            *library = library::scan();
            if crate::avatar::asset_file_path(&request.avatar).exists() {
                if settings.avatar.file == request.avatar {
                    current.reload = true;
                } else {
                    settings.avatar.file = request.avatar.clone();
                }
                panel.state.link_message = Some(format!("Snapera Create sent {}", request.avatar));
            } else {
                panel.state.link_message = Some(format!("Snapera Create sent {}, but it isn't there", request.avatar));
            }
        }
    }
    let Sources {
        capture,
        tracking,
        stats,
        bones,
        avatar_failed,
        preview,
        output,
        dialogs,
        levels,
        face_shapes,
        mut shape_preview,
        mut face_test,
        control_problem,
        backdrop_pick,
        backdrop_problem,
        cutouts,
        face,
        images,
        vcam,
        spout,
        obs_plugin,
        stream_deck,
        advice,
        mic,
        upscale,
    } = sources;
    let ctx = context.get_mut();
    if !panel.fonts_installed {
        // New fonts only take effect from egui's next pass, so draw nothing
        // this frame; drawing now would ask for the bold font too early.
        theme::install_fonts(ctx);
        add_world_fonts(ctx);
        panel.fonts_installed = true;
        // Developer check: start on a given section (see `devshot`).
        if let Some(file) = crate::devshot::preview_file() {
            let item = crate::browse_api::Item {
                site: crate::browse_api::Site::PolyPizza,
                id: file.clone(),
                name: "Preview check".into(),
                author: "Snapera".into(),
                kind: crate::browse_api::Kind::Avatar,
                free: true,
                paid: false,
                license: "CC0".into(),
                thumb: String::new(),
                big: String::new(),
                page: String::new(),
                shop: None,
                size: None,
            };
            browse_preview.show_file(&item, &file);
            panel.state.browse.selected = Some(item);
        }
        if let Some(name) = crate::devshot::start_section() {
            panel.state.section = match name.as_str() {
                "scene" => Section::Props,
                "camera" => Section::Output,
                "tracking" => Section::Tracking,
                "cutouts" => Section::Cutouts,
                "triggers" | "twitch" => Section::Triggers,
                "youtube" => Section::Triggers,
                "vr" => Section::Vr,
                "browse" => Section::Browse,
                "output" => Section::Output,
                "style" | "settings" => Section::Settings,
                _ => Section::Avatar,
            };
        }
        return;
    }

    if panel.logo.is_none()
        && let Some((px, w, h)) = crate::icon::icon_rgba()
    {
        let image = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &px);
        panel.logo = Some(ctx.load_texture("snapera-logo", image, egui::TextureOptions::LINEAR));
    }
    let status = capture.status();
    let mic_status = mic.status();
    let heard = mic.voice();
    let (tracking_fps, tracking_ms) = tracking.0.stats();
    let bone_names = bones.names();
    let webcam = user_textures.add_image(EguiTextureHandle::Weak(preview.image.id()));
    let output_texture = user_textures.add_image(EguiTextureHandle::Weak(output.handle.id()));
    // Scenes that can be imported: other avatars', and those from before
    // scenes were per avatar.
    let own_key = crate::settings::avatar_key(&settings.avatar.file);
    let trigger_lines: Vec<String> = trigger_log.0.iter().cloned().collect();
    let import_scenes: Vec<panel::ImportScene> = library
        .scenes
        .iter()
        .filter(|(avatar, _)| **avatar != own_key)
        .flat_map(|(avatar, scenes)| scenes.iter().map(move |e| (avatar.as_str(), e)))
        // (Once those were copied to an avatar, the copies are what's
        // listed: the originals would show under names since changed.)
        .chain(library.earlier_scenes.iter().filter(|_| library.scenes.is_empty()).map(|e| ("", e)))
        .map(|(avatar, e)| panel::ImportScene {
            file: e.file.clone(),
            name: e.name.clone(),
            avatar: avatar.to_owned(),
        })
        .collect();
    let remote_notes = remote.notes();
    let info = PanelInfo {
        cameras: &status.cameras,
        camera_selected: status.selected,
        camera_status: &status.status,
        camera_fps: status.fps,
        tracking: tracking.0.state().tracking,
        tracking_fps,
        tracking_ms,
        output_fps: stats.fps,
        frame_ms: stats.frame_ms,
        avatars: &library.avatars,
        library_notice: library.notice.as_ref(),
        browse_preview: if panel.state.section == panel::Section::Browse && browse_preview.is_open() {
            browse_preview_view
                .as_ref()
                .map(|v| (browse_preview.state().1, user_textures.add_image(EguiTextureHandle::Weak(v.image.id()))))
        } else {
            None
        },
        prop_files: &library.props,
        scene_files: library.scenes_of(&settings.avatar.file),
        import_scenes: &import_scenes,
        scene_dirty,
        bones: &bone_names,
        preview: (preview.width > 0).then(|| {
            (
                webcam,
                bevy_egui::egui::Vec2::new(preview.width as f32, preview.height as f32),
            )
        }),
        output: Some((
            output_texture,
            bevy_egui::egui::Vec2::new(output.width as f32, output.height as f32),
        )),
        upscale: upscale.clone(),
        // (Only built while Browse is open: it copies every result.)
        browse: match panel.state.section {
            panel::Section::Browse => browse.view(),
            // (Settings shows the sign-ins: without them it said "sign in"
            // to someone signed in.)
            panel::Section::Settings => browse.accounts_view(),
            _ => Default::default(),
        },
        avatar_failed: avatar_failed.0.clone(),
        avatar_loading: !settings.avatar.file.is_empty()
            && bones.by_name.is_empty()
            && avatar_failed.0.is_none()
            && crate::avatar::asset_file_path(&settings.avatar.file).exists(),
        props_loading: scene_loading.holding().then_some((scene_loading.waiting, scene_loading.total)),
        calibrating: calibration.now(),
        calibrated: calibration.last.clone(),
        dlss_fetch: dlss_fetch.state(),
        twitch: twitch.status(),
        youtube: youtube.status(),
        kick: kick.status(),
        remote_notes: (&remote_notes.0, &remote_notes.1, &remote_notes.2),
        clips: &clips.list,
        clip_playing: clip_playing.is_on().then(|| (clip_playing.file.as_str(), clip_playing.progress())),
        clip_problem: clip_playing.problem.as_deref(),
        spout: spout.status(),
        spout_copy_reason: spout.copy_reason(),
        obs_plugin: (obs_plugin.installed(), obs_plugin.install_state()),
        stream_deck: (stream_deck.found(), stream_deck.install_state()),
        grip_result: grip_fit.result.clone(),
        output_advice: advice.get(),
        youtube_units: youtube.units(),
        trigger_log: &trigger_lines,
        hands_seen: tracking.0.state().hands.map(|h| h.is_some()),
        mouth_level: levels.mouth,
        blink_level: levels.blink,
        face_levels: (levels.brow, levels.smile, levels.gaze),
        face_shapes: &face_shapes.shapes,
        face_file: &face_shapes.file,
        control_problem: control_problem.0.as_deref(),
        background_problem: backdrop_problem.0.as_deref(),
        face_shows: levels.shows,
        mic: panel::MicView {
            devices: &mic_status.devices,
            status: &mic_status.status,
            listening: mic_status.listening,
            db: heard.db,
            level: heard.level,
            vowels: heard.vowels,
            vowel_shapes: levels.vowel_shapes,
        },
        cutout_previews: cutouts.as_deref().map(|c| {
            c.images().map(|handle| {
                let size = images
                    .get(handle)
                    .map_or(bevy_egui::egui::Vec2::new(16.0, 10.0), |i| {
                        bevy_egui::egui::Vec2::new(i.width() as f32, i.height() as f32)
                    });
                (
                    user_textures.add_image(EguiTextureHandle::Weak(handle.id())),
                    size,
                )
            })
        }),
        cutout_status: &face.status,
        vcam: {
            let v = vcam.status();
            panel::VcamView {
                supported: v.supported,
                installed: v.installed,
                running: v.running,
                in_use: v.in_use,
                busy: v.busy,
                message: v.message,
                problem: v.problem,
            }
        },
        version: crate::VERSION,
        gizmo: gizmo.clone(),
        prop_hover: prop_hover.id.map(|id| panel::PropHoverView {
            id,
            right: prop_hover.right,
            up: prop_hover.up,
            depth: prop_hover.depth,
        }),
        create_running: create.1,
        logo: panel.logo.as_ref().map(egui::TextureHandle::id),
    };

    // Browse's thumbnails: those that arrived become pictures the panel can
    // draw; those it shows but hasn't got are asked for.
    if panel.state.section == panel::Section::Browse {
        for (url, picture) in browse.take_pictures() {
            let image = egui::ColorImage::from_rgba_unmultiplied(picture.size, &picture.rgba);
            let texture = ctx.load_texture(format!("browse:{url}"), image, egui::TextureOptions::LINEAR);
            panel.state.browse.pictures.insert(url, texture);
        }
        for item in &info.browse.items {
            if !panel.state.browse.pictures.contains_key(&item.thumb) {
                browse.want_picture(&item.thumb);
            }
        }
        // The one being looked at: its bigger picture.
        if let Some(item) = &panel.state.browse.selected
            && !panel.state.browse.pictures.contains_key(&item.big)
        {
            browse.want_big_picture(&item.big);
        }
    }
    // Edit a copy, so the settings only count as changed when something changed.
    let mut edited = settings.0.clone();
    let actions = panel::draw(ctx, &mut edited, &mut panel.state, &info);
    prop_hover_request.0 = panel.state.hover_request.take().map(|[x, y]| Vec2::new(x, y));
    // The preview closes (its model goes) when Browse does, or on Close.
    if browse_preview.is_open() && (panel.state.section != panel::Section::Browse || panel.state.browse.selected.is_none()) {
        browse_preview.close();
        panel.state.browse.selected = None;
    }
    // The handles show for the selected prop while Props is open.
    let wanted_gizmo = crate::props::PropGizmoRequest {
        selected: panel
            .state
            .selected_prop
            .filter(|_| !panel.state.clean && panel.state.section == Section::Props && !edited.scene.locked),
        attaching: panel.state.attaching.is_some() && !edited.scene.locked,
    };
    if *gizmo_request != wanted_gizmo {
        *gizmo_request = wanted_gizmo;
    }
    if let Some(picked) = panel.state.attach_picked.take() {
        attach.0.push(picked);
        panel.state.attaching = None;
    }
    let busy = ctx.wants_keyboard_input();
    if typing.0 != busy {
        typing.0 = busy;
    }

    if edited != settings.0 {
        settings.0 = edited;
    }
    // The shape being tried in the face-shape editor is held on the avatar
    // (only while that editor is open and showing).
    let trying = crate::faceshapes::ShapePreview(
        panel.state.face_editor.preview.clone().filter(|_| panel.state.face_editor.open && panel.state.section == Section::Avatar && panel.state.wizard.is_none()),
    );
    if *shape_preview != trying {
        *shape_preview = trying;
    }
    let editing = panel.state.face_editor.open && panel.state.section == Section::Avatar && panel.state.wizard.is_none();
    let testing = crate::faceshapes::FaceTest(panel.state.face_editor.test.filter(|_| editing));
    if *face_test != testing {
        *face_test = testing;
    }
    // (The setup's camera page shows the webcam too.)
    let show_webcam = !panel.state.clean
        && match panel.state.wizard {
            Some(page) => page == wizard::Page::Camera,
            None => panel.state.section == Section::Output,
        };
    if wanted.0 != show_webcam {
        wanted.0 = show_webcam;
    }

    // Features switched off don't go online: what's asked of them is
    // dropped, and anything they had open is closed.
    let online = settings.online;
    if !online.twitch {
        twitch.disconnect();
    }
    if !online.youtube {
        youtube.disconnect();
    }
    if !online.kick && kick.status() != crate::kick::Status::Off {
        kick.disconnect();
    }
    for action in actions {
        if panel::goes_online(&action).is_some_and(|feature| !feature.allowed(&online)) {
            continue;
        }
        match action {
            Action::AddAvatar => dialogs.open(Kind::Avatar),
            Action::PickBackground => backdrop_pick.open(),
            Action::AddProp => dialogs.open(Kind::Prop),
            Action::AddPropFromLibrary(file) => {
                let prop = library::new_prop(&settings, &file);
                panel.state.selected_prop = Some(prop.id);
                settings.props.push(prop);
            }
            Action::RefreshLibrary => *library = library::scan(),
            Action::RemoveAvatar(file) => {
                match library::remove(&file) {
                    Ok(()) => info!("Moved {file} to the Recycle Bin"),
                    Err(err) => warn!("Could not remove {file}: {err}"),
                }
                *library = library::scan();
                browse.forget(&file);
                // If it was in use, switch to another avatar.
                if settings.avatar.file == file
                    && let Some(next) = library.avatars.first()
                {
                    settings.avatar.file = next.file.clone();
                }
            }
            Action::RemoveProp(file) => {
                match library::remove(&file) {
                    Ok(()) => info!("Moved {file} to the Recycle Bin"),
                    Err(err) => warn!("Could not remove {file}: {err}"),
                }
                *library = library::scan();
                browse.forget(&file);
                // Take it out of the scene too.
                settings.props.retain(|p| p.file != file);
            }
            Action::EditInCreate(file) => {
                let opened = link::send(SnaperaApp::Create, &file).and_then(|()| {
                    if create.1 { Ok(()) } else { link::start(SnaperaApp::Create) }
                });
                let opened = opened.map_err(create_missing);
                panel.state.link_message = Some(match opened {
                    Ok(()) => format!("Opening {file} in Snapera Create"),
                    Err(e) => e,
                });
            }
            Action::NewInCreate => {
                let opened = link::send(SnaperaApp::Create, "").and_then(|()| {
                    if create.1 { Ok(()) } else { link::start(SnaperaApp::Create) }
                });
                let opened = opened.map_err(create_missing);
                panel.state.link_message = Some(match opened {
                    Ok(()) => "Opening Snapera Create for a new avatar".to_owned(),
                    Err(e) => e,
                });
            }
            Action::SaveScene(name) => {
                let scene = SceneSnapshot::of(&settings);
                match library::save_scene(&settings.avatar.file, &name, &scene.to_saved()) {
                    Ok(file) => {
                        info!("Saved scene {file}");
                        settings.scene.name = library::scene_name(&file).to_owned();
                        panel.state.scene_name.clone_from(&settings.scene.name);
                        *scene_saved = Some(scene);
                        *library = library::scan();
                        panel.state.scene_message = None;
                    }
                    Err(e) => panel.state.scene_message = Some(format!("Not saved: {e}")),
                }
            }
            Action::LoadScene(file) => match library::load_scene(&file) {
                Ok(scene) => {
                    apply_scene(&mut settings, scene, library::scene_name(&file));
                    panel.state.scene_name.clone_from(&settings.scene.name);
                    *scene_saved = Some(SceneSnapshot::of(&settings));
                    panel.state.selected_prop = None;
                    panel.state.scene_message = None;
                }
                Err(e) => panel.state.scene_message = Some(e),
            },
            Action::AttachProp(id, to) => attach.0.push((id, to)),
            Action::FitFingers(id, side) => grip_fit.request = Some((id, side)),
            Action::RenameAvatar(file, name) => match library::rename_avatar(&file, &name) {
                Ok(renamed) => {
                    // The same avatar under a new name: its scene, pose and
                    // placement stay as they are.
                    if *scene_avatar == file {
                        scene_avatar.clone_from(&renamed);
                    }
                    settings.avatar_renamed(&file, &renamed);
                    *library = library::scan();
                    panel.state.rename_avatar = None;
                    panel.state.link_message = None;
                }
                Err(e) => panel.state.link_message = Some(e),
            },
            Action::RenameScene(file, name) => match library::rename_scene(&file, &name) {
                Ok(renamed) => {
                    // The scene on screen keeps its link to the file.
                    if settings.scene.name == library::scene_name(&file) {
                        settings.scene.name = library::scene_name(&renamed).to_owned();
                        panel.state.scene_name.clone_from(&settings.scene.name);
                    }
                    *library = library::scan();
                    panel.state.rename_scene = None;
                    panel.state.scene_message = None;
                }
                Err(e) => panel.state.scene_message = Some(e),
            },
            Action::ImportScene { file, with_pose } => {
                let imported = library::import_scene(&file, &settings.avatar.file, with_pose)
                    .and_then(|copy| library::load_scene(&copy).map(|scene| (copy, scene)));
                match imported {
                    Ok((copy, scene)) => {
                        apply_scene(&mut settings, scene, library::scene_name(&copy));
                        panel.state.scene_name.clone_from(&settings.scene.name);
                        *scene_saved = Some(SceneSnapshot::of(&settings));
                        *library = library::scan();
                        panel.state.selected_prop = None;
                        panel.state.import_scene = None;
                        panel.state.scene_message = Some(format!("Imported as {}", settings.scene.name));
                    }
                    Err(e) => panel.state.scene_message = Some(e),
                }
            }
            Action::OpenNewScene => {
                let mut draft = panel::NewSceneDraft::default();
                // The scene you're in, unsaved changes and all.
                if !settings.props.is_empty()
                    || settings.avatar.placement() != AvatarPlacement::NEUTRAL
                    || !settings.scene.hidden_limbs.is_empty()
                {
                    let name = if settings.scene.name.is_empty() {
                        "This scene (unsaved)".to_owned()
                    } else {
                        format!("This scene ({})", settings.scene.name)
                    };
                    draft.sources.push(
                        panel::SceneSource::new(name, Some(settings.avatar.placement()), settings.props.clone())
                            .with(Some(settings.pose.clone()), settings.scene.hidden_limbs.clone()),
                    );
                }
                for entry in library.scenes_of(&settings.avatar.file) {
                    if entry.name == settings.scene.name && !scene_dirty {
                        continue; // Same as "This scene".
                    }
                    match library::load_scene(&entry.file) {
                        Ok(scene) => draft.sources.push(
                            panel::SceneSource::new(entry.name.clone(), scene.avatar, scene.props)
                                .with(scene.pose, scene.hidden_limbs),
                        ),
                        Err(e) => warn!("Couldn't read the scene {}: {e}", entry.file),
                    }
                }
                panel.state.new_scene = Some(draft);
                panel.state.confirm_scene = None;
            }
            Action::CloseNewScene => panel.state.new_scene = None,
            Action::NewScene(new) => {
                let imported = !new.is_empty();
                settings.props = new.props;
                settings.scene.hidden_limbs = new.hidden_limbs.unwrap_or_default();
                if let Some(pose) = new.pose {
                    settings.pose = pose;
                }
                settings.avatar.place(new.avatar.unwrap_or(AvatarPlacement::NEUTRAL));
                settings.scene.name.clear();
                panel.state.scene_name.clear();
                panel.state.selected_prop = None;
                panel.state.new_scene = None;
                // Nothing imported: an empty scene isn't an unsaved change.
                // Something imported: it's new and unsaved.
                *scene_saved = Some(if !imported {
                    SceneSnapshot::of(&settings)
                } else {
                    SceneSnapshot::default()
                });
            }
            Action::RemoveScene(file) => {
                match library::remove(&file) {
                    Ok(()) => info!("Moved {file} to the Recycle Bin"),
                    Err(e) => warn!("Couldn't remove {file}: {e}"),
                }
                *library = library::scan();
            }
            Action::RefreshCameras => capture.request_refresh(),
            Action::RefreshMicrophones => mic.request_refresh(),
            Action::VoiceGateFromRoom => {
                // Just above the loudest moment of the last second and a half.
                if let Some(peak) = mic.recent_peak_db() {
                    settings.voice.gate_db = (peak + 6.0).round().clamp(-70.0, -15.0);
                }
            }
            Action::Recalibrate => tracking.0.request_recalibration(),
            Action::BrowseSearch(query) => {
                browse.know_accounts(&settings.browse);
                browse.search(query, false, &settings.browse);
            }
            Action::BrowseMore => browse.search(crate::browse_api::Query::default(), true, &settings.browse),
            Action::BrowseRetry(site) => browse.retry(site, &settings.browse),
            Action::BrowseDownload(item) => browse.download(*item, &settings.browse),
            Action::BrowseDownloadAnyway(item) => browse.download_anyway(*item, &settings.browse),
            Action::BrowseShowHidden => browse.show_hidden(),
            Action::BrowseSignIn(site) => browse.sign_in(site, &settings.browse),
            Action::BrowseSignOut(site) => browse.sign_out(site),
            Action::BrowseOpen(url) => crate::browse::open_link(&url),
            Action::BrowsePreview(item) => {
                browse_preview.show(&browse, &item);
                panel.state.browse.selected = Some(*item);
            }
            Action::BrowsePreviewTurn(across, up) => browse_preview.turn(across, up),
            Action::BrowseUseAvatar(file) => {
                *library = library::scan();
                settings.avatar.file = file;
            }
            Action::Calibrate(kind) => calibration.start(kind),
            Action::CalibrateStop => calibration.stop(),
            Action::OpenAssetsFolder => library::open_assets_folder(),
            Action::OpenLogsFolder => library::open_folder(&crate::logfile::folder()),
            Action::CheckForUpdates => crate::updates::check(),
            Action::OpenProgramFolder => crate::dlss::open_program_folder(),
            Action::FetchDlssLibrary => dlss_fetch.start(),
            Action::TwitchConnect => twitch.connect(&settings.twitch, stream_events.clone()),
            Action::TwitchDisconnect => twitch.disconnect(),
            Action::TwitchForget => {
                twitch.disconnect();
                settings.twitch.refresh_token.clear();
                settings.twitch.login.clear();
                // (And a Client ID kept from an older build: Snapera's own
                // is used from here on.)
                settings.twitch.client_id.clear();
            }
            Action::InstallObsPlugin => obs_plugin.install(),
            Action::InstallStreamDeck => {
                stream_deck.install();
                settings.control.stream_deck = true;
            }
            Action::YouTubeConnect => youtube.connect(&settings.youtube, stream_events.clone()),
            Action::YouTubeDisconnect => youtube.disconnect(),
            Action::KickConnect => kick.connect(&settings.kick, stream_events.clone()),
            Action::KickDisconnect => kick.disconnect(),
            Action::AddAnimation => clip_pick.open(),
            Action::PlayAnimation(file, looped) => crate::animation::play(&file, looped),
            Action::StopAnimation => crate::animation::stop(),
            Action::RemoveAnimation(file) => {
                crate::animation::stop();
                match library::remove(&file) {
                    Ok(()) => info!("Moved {file} to the Recycle Bin"),
                    Err(err) => warn!("Could not remove {file}: {err}"),
                }
            }
            Action::YouTubeForget => {
                youtube.disconnect();
                settings.youtube.refresh_token.clear();
                settings.youtube.channel.clear();
            }
            Action::TestTrigger(id) => {
                if let Some(trigger) = settings.triggers.iter().find(|t| t.id == id) {
                    // (A key's trigger may have no key: it goes by itself.)
                    let event = match trigger.when {
                        crate::triggers::When::Shortcut { .. } => crate::triggers::StreamEvent::Run { id },
                        _ => trigger.when.example(),
                    };
                    stream_events.push(event);
                }
            }
            Action::InstallCamera(install) => crate::vcam::install(&vcam, install),
            Action::OpenCameraLog => crate::vcam::open_log(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_prop_just_added_is_selected() {
        assert_eq!(just_added(&[1, 2], &[1, 2, 5]), Some(5));
        assert_eq!(just_added(&[], &[3]), Some(3));
        // Nothing new, one removed, or a whole other scene: nothing.
        assert_eq!(just_added(&[1, 2], &[1, 2]), None);
        assert_eq!(just_added(&[1, 2], &[1]), None);
        assert_eq!(just_added(&[1, 2], &[7, 8]), None);
    }

    #[test]
    fn edits_are_undone_a_whole_edit_at_a_time() {
        let scene = |x: f32| SceneSnapshot {
            avatar: AvatarPlacement {
                position: [x, 0.0, 0.0],
                ..AvatarPlacement::NEUTRAL
            },
            ..Default::default()
        };
        let mut undo = Undo::default();
        assert_eq!(undo.follow(scene(0.0), 0.0, None), None);
        // A drag: many changes, then left alone. Nothing to undo before
        // anything changed.
        assert_eq!(undo.follow(scene(0.0), 0.1, Some(false)), None);
        for (i, x) in [0.1, 0.2, 0.3].into_iter().enumerate() {
            assert_eq!(undo.follow(scene(x), 1.0 + i as f64 * 0.1, None), None);
        }
        assert_eq!(undo.follow(scene(0.3), 2.0, None), None);
        // A second edit, undone before it's even settled: back to the
        // end of the drag, then to the start.
        assert_eq!(undo.follow(scene(0.5), 3.0, None), None);
        assert_eq!(undo.follow(scene(0.5), 3.1, Some(false)), Some(scene(0.3)));
        assert_eq!(undo.follow(scene(0.3), 3.2, Some(false)), Some(scene(0.0)));
        assert_eq!(undo.follow(scene(0.0), 3.3, Some(false)), None);
        // Forward again, both steps.
        assert_eq!(undo.follow(scene(0.0), 3.4, Some(true)), Some(scene(0.3)));
        assert_eq!(undo.follow(scene(0.3), 3.5, Some(true)), Some(scene(0.5)));
        assert_eq!(undo.follow(scene(0.5), 3.6, Some(true)), None);
        // A new edit after going back drops what was ahead.
        assert_eq!(undo.follow(scene(0.5), 3.7, Some(false)), Some(scene(0.3)));
        assert_eq!(undo.follow(scene(0.9), 4.0, None), None);
        assert_eq!(undo.follow(scene(0.9), 5.0, Some(true)), None);
        assert_eq!(undo.follow(scene(0.9), 5.1, Some(false)), Some(scene(0.3)));
    }

    #[test]
    fn systems_have_no_conflicts() {
        crate::system_check::assert_valid((
            setup_ui_camera,
            toggle_controls_key,
            share_output_only,
            scale_ui,
            draw_panel,
        ));
    }

    #[test]
    fn zoom_follows_the_window() {
        let theme = ThemeSettings::default();
        assert!((ui_zoom(&theme, DESIGN_SIZE) - 1.0).abs() < 1e-6);
        assert!((ui_zoom(&theme, DESIGN_SIZE * 1.5) - 1.5).abs() < 1e-6);
        // Very small windows stop shrinking at 70%.
        assert!((ui_zoom(&theme, DESIGN_SIZE * 0.3) - 0.7).abs() < 1e-6);
        let fixed = ThemeSettings {
            scale_with_window: false,
            ui_scale: 1.2,
            ..ThemeSettings::default()
        };
        assert!((ui_zoom(&fixed, DESIGN_SIZE * 2.0) - 1.2).abs() < 1e-6);
    }
}


/// Adds Windows' own fonts for Japanese, Korean and Chinese after the
/// app's, so names in those scripts (an avatar's parts and switches, a
/// model's title) show as written and not as boxes. Each is used only
/// for letters the app's font lacks; one that isn't on the PC is left
/// out.
fn add_world_fonts(ctx: &bevy_egui::egui::Context) {
    use bevy_egui::egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};
    use bevy_egui::egui::{FontData, FontFamily};
    let folder = std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into())).join("Fonts");
    // (The first of each that's there.)
    for (name, files) in [("japanese", &["YuGothM.ttc", "meiryo.ttc", "msgothic.ttc"][..]), ("korean", &["malgun.ttf"][..]), ("chinese", &["msyh.ttc", "simsun.ttc"][..])] {
        let Some(bytes) = files.iter().find_map(|f| std::fs::read(folder.join(f)).ok()) else { continue };
        ctx.add_font(FontInsert::new(
            name,
            FontData::from_owned(bytes),
            vec![
                InsertFontFamily { family: FontFamily::Proportional, priority: FontPriority::Lowest },
                InsertFontFamily { family: FontFamily::Name(theme::BOLD.into()), priority: FontPriority::Lowest },
                InsertFontFamily { family: FontFamily::Monospace, priority: FontPriority::Lowest },
            ],
        ));
    }
}
