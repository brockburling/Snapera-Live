//! Snapera Live: your face-tracked avatar, live for streams and calls.
//!
//! One window: settings on the left, the live output on the right. F1 shows
//! only the output, for OBS. Avatars are made and edited in the other app,
//! Snapera Create (see `snapera_shared::link`).
//!
//! - `capture`: webcam on its own thread. `tracking`: face tracking on its own thread.
//! - `mic`: the microphone on its own thread; `voice`: loudness and vowels, for lip sync.
//! - `avatar`, `rig`, `props`: the avatar, its pose and face, and extra objects.
//! - `output`: the avatar rendered to an image; camera, lights and quality.
//! - `ui`: the interface. `library`: avatar and prop files.
//! - `settings` + `persist`: everything the user can change, saved automatically.
//! - `splash`: the splash screen while it starts.

// The itch.io build (package.cmd) opens no terminal window; its log is in
// the settings folder's logs (see `logfile`).
#![cfg_attr(all(windows, feature = "no-console"), windows_subsystem = "windows")]

#[macro_use]
mod logfile;
// Making other kinds of character into VRM avatars: shared with Snapera
// Create (built into each app), in `crates/shared/src/convert`.
use snapera_shared::convert::{fbx_model, glb_avatar, unity_package};
mod avatar;
mod calibrate;
mod idle;
mod locked;
mod browse;
mod browse_api;
mod browse_preview;
mod capture;
mod cutouts;
mod devshot;
mod dlss;
mod icon;
/// Avatar files, shared with the other app.
pub(crate) use snapera_shared::edits;
mod vrm1_support;
mod parts;
mod translate;
mod faceanchor;
mod fsr_sdk;
mod grip;
mod handrig;
mod hands;
mod animation;
mod backdrop;
mod face_more;
mod faceshapes;
mod remote;
mod steamvr;
mod kick;
mod shortcuts;
mod library;
mod collide;
mod updates;
mod magnet;
mod mic;
mod output;
mod perf;
mod persist;
mod placement;
mod preview;
mod rawcam;
mod props;
mod realmouse;
mod rig;
mod overlays;
mod settings;
mod splash;
mod stabilize;
#[cfg(test)]
mod system_check;
mod tracking;
mod tray;
mod webcam_picture;
mod triggers;
mod advice;
mod alpha;
mod obs_plugin;
mod streamdeck;
mod spout;
mod spout_direct;
mod twitch;
mod youtube;
mod youtube_grpc;
mod upscale;
mod ui;
mod vcam;
mod voice;

use bevy::app::{TaskPoolOptions, TaskPoolPlugin};
use bevy::prelude::*;

/// Version shown in the app: major.minor, plus .patch for small changes.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Warnings that are expected and harmless, kept out of the terminal
/// (`RUST_LOG` still overrides this):
/// - bevy_vrm: "VRM extension not found" for VRM 1.0 files, which it doesn't
///   read (vrm1_support does);
/// - bevy_gltf: "Unknown vertex attribute TEXCOORD_2" from some exporters;
/// - bevy_ecs::hierarchy: B0004 while a VRM 1.0 avatar spawns, before
///   vrm1_support gives its bones visibility;
/// - bevy_render::render_phase: an internal renderer notice.
const QUIET_LOGS: &str = "wgpu=error,naga=warn,bevy_vrm::extensions=error,bevy_gltf::loader=error,\
                          bevy_ecs::hierarchy=error,bevy_render::render_phase=error";

/// The threads Bevy keeps for sharing out a frame's work: one, beside the main
/// one. (By default it takes most of the processor's. Snapera's frame is
/// over in two or three milliseconds, too soon for sharing it out to pay:
/// waking a dozen threads for it took a third of a processor core, more
/// than the work itself, and a game wants those threads.)
fn helpers() -> TaskPoolOptions {
    let mut options = TaskPoolOptions::default();
    options.compute.min_threads = 1;
    options.compute.max_threads = 1;
    options
}

/// Runs a frame's systems one after another on the main thread, for the same
/// reason. (Loading files and building shaders still have their own threads.)
fn one_at_a_time(app: &mut App) {
    use bevy::ecs::schedule::{ExecutorKind, Schedules};
    let each = |world: &mut World| {
        for (_, schedule) in world.resource_mut::<Schedules>().iter_mut() {
            schedule.set_executor_kind(ExecutorKind::SingleThreaded);
        }
    };
    each(app.world_mut());
    if let Some(render) = app.get_sub_app_mut(bevy::render::RenderApp) {
        each(render.world_mut());
    }
}

fn main() {
    // Other apps' overlays stay out (before any thread starts).
    overlays::keep_out();
    // Started as administrator to install or remove the virtual camera.
    if let Some(code) = vcam::handle_command_line() {
        std::process::exit(code);
    }
    // Already running, in the tray: that one opens, and this one is done.
    if tray::open_the_running_one() {
        return;
    }
    // The splash first: it's up while everything below starts.
    let test_monitor = placement::test_monitor();
    splash::show(test_monitor.or_else(settings::last_window));
    // The library (avatars, props, scenes in Documents\Snapera): filled the
    // first time from what came with the program, or a library kept beside
    // it before.
    splash::stage("Setting up your library…", 0.03);
    let copied = snapera_shared::paths::fill_library();
    if copied > 0 {
        eprintln!("Snapera Live: copied {copied} files into the library at {}", snapera_shared::paths::library_dir().display());
    }
    splash::stage("Reading your settings…", 0.05);
    let mut settings = settings::load();
    if settings.online.asked && settings.online.updates {
        updates::check();
    }
    // AMD's FSR SDK needs the Vulkan renderer. If Snapera died the last
    // time that upscaler was starting, it's switched back to FSR 1.
    let mut renderer = bevy::render::settings::WgpuSettings::default();
    let upscaler = settings.output.upscaler;
    if upscaler != settings::Upscaler::Fsr1 {
        let usable = match upscaler {
            settings::Upscaler::FsrSdk => fsr_sdk::dlls_present(),
            _ => dlss::built_in(),
        };
        if fsr_sdk::guard::failed_last_time() {
            eprintln!("Snapera Live closed while its upscaler (FSR 4 / 3.1 or DLSS) was starting last time: using FSR 1.");
            settings.output.upscaler = settings::Upscaler::Fsr1;
            let _ = settings::save(&settings);
            fsr_sdk::guard::passed();
        } else if usable {
            // Both need the Vulkan renderer.
            renderer.backends = Some(bevy::render::settings::Backends::VULKAN);
        }
    }

    splash::stage("Starting the camera and face tracking…", 0.15);
    let shared = capture::SharedSlot::default();
    let tracker = tracking::TrackerShared::default();
    tracker.set_enabled(settings.tracking.enabled);
    tracker.set_hands(settings.tracking.hands, settings.tracking.hands_swap);
    tracker.set_cutouts(settings.cutouts.enabled);
    tracking::spawn_tracking_thread(tracker.clone());
    let capture = capture::CaptureControl::new(capture::CaptureConfig::from(&settings.camera));
    capture::spawn_capture_thread(shared.clone(), tracker.clone(), capture.clone());

    splash::stage("Starting the graphics…", 0.3);
    // Hidden behind the splash until the avatar and props are in (`splash`).
    let mut window = output::main_window(&settings.output);
    if let Some(place) = test_monitor {
        settings.window = place;
        window.focused = false;
    }
    placement::at_start(&mut window, &settings.window);
    window.visible = !splash::hide_main_window();
    let mut app = App::new();
    dlss::before_plugins(&mut app);
    locked::register(&mut app, snapera_shared::paths::assets_relative());
    app.add_plugins(
            DefaultPlugins
                .set(TaskPoolPlugin { task_pool_options: helpers() })
                .set(WindowPlugin {
                    primary_window: Some(window),
                    ..default()
                })
                // Pipelined rendering draws each frame one frame later, in
                // exchange for overlapping work. Snapera's frames are light,
                // so it is off: the avatar reacts a frame sooner.
                .disable::<bevy::render::pipelined_rendering::PipelinedRenderingPlugin>()
                // The assets folder both apps share.
                .set(AssetPlugin {
                    file_path: snapera_shared::paths::assets_relative().into(),
                    ..default()
                })
                .set(bevy::render::RenderPlugin {
                    render_creation: renderer.into(),
                    ..default()
                })
                .set(bevy::log::LogPlugin {
                    filter: QUIET_LOGS.into(),
                    // Also into logs/snapera-live.log (and the freeze detector).
                    custom_layer: logfile::layer,
                    ..default()
                }),
        )
        .insert_resource(output::update_mode(settings.output.fps_cap))
        .insert_resource(persist::AppSettings(settings))
        .insert_resource(shared)
        .insert_resource(capture)
        .insert_resource(rig::Tracking(tracker))
        .add_plugins((logfile::LogFilePlugin, splash::SplashPlugin, browse_preview::BrowsePreviewPlugin, rawcam::RawCameraPlugin, placement::PlacementPlugin, tray::TrayPlugin))
        .add_plugins((
            persist::PersistPlugin,
            output::OutputPlugin,
            avatar::AvatarPlugin,
            rig::RigPlugin,
            props::PropsPlugin,
            cutouts::CutoutsPlugin,
            preview::PreviewPlugin,
            library::LibraryPlugin,
            ui::UiPlugin,
            vcam::VcamPlugin,
            spout::SpoutPlugin,
            mic::MicPlugin,

            vrm1_support::Vrm1Plugin,
            devshot::DevShotPlugin,
            icon::IconPlugin,
        ))
        .add_plugins(streamdeck::StreamDeckPlugin)
        .add_plugins((upscale::UpscalePlugin, fsr_sdk::FsrSdkPlugin, dlss::DlssSetupPlugin, parts::PartsPlugin))
        .add_plugins((kick::KickPlugin, remote::RemotePlugin, animation::AnimationPlugin, steamvr::SteamVrPlugin))
        .add_plugins((triggers::TriggersPlugin, shortcuts::ShortcutsPlugin, backdrop::BackdropPlugin, twitch::TwitchPlugin, youtube::YouTubePlugin, obs_plugin::ObsPluginPlugin, advice::AdvicePlugin, alpha::AlphaPlugin, spout_direct::SpoutDirectPlugin, grip::GripPlugin, magnet::MagnetPlugin, collide::CollidePlugin, realmouse::RealMousePlugin, calibrate::CalibrationPlugin, browse::BrowsePlugin));
    one_at_a_time(&mut app);
    app.run();
}
