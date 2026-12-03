//! The output: the avatar rendered into an image at the output resolution.
//!
//! The control panel shows that image beside the settings, and fills the
//! window with it when the controls are hidden (F1), which is what OBS
//! captures. Rendering to an image keeps the output resolution independent of
//! the window size. Camera, lights, background and quality follow the Output
//! settings, live.

use std::time::Duration;

use bevy::camera::visibility::RenderLayers;
use bevy::camera::{ClearColorConfig, ImageRenderTarget, RenderTarget};
use bevy::light::GlobalAmbientLight;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureFormat, TextureUsages};
use bevy::window::{PresentMode, PrimaryWindow};
use bevy::winit::{UpdateMode, WinitSettings};
use bevy_vrm::mtoon::MtoonSun;

use crate::persist::AppSettings;
use crate::settings::OutputSettings;

pub struct OutputPlugin;

impl Plugin for OutputPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<OutputStats>()
            .insert_resource(FrameLimiter {
                last: std::time::Instant::now(),
            })
            // At the start of each frame, so the frame then uses the newest
            // tracking result rather than one from before the wait.
            .add_systems(First, limit_frame_rate)
            .add_systems(Startup, setup_scene)
            .add_systems(Update, (apply_output, measure_fps));
    }
}

/// Marks the cameras that render into the output image.
#[derive(Component)]
pub struct OutputCamera;

/// Whether the controls are hidden (F1) and the window shows only the
/// output. The Snapera Camera is off meanwhile: the window is what's being
/// captured, so no frames need copying off the graphics card.
#[derive(Resource, Default, PartialEq, Clone, Copy)]
pub struct OutputOnly(pub bool);

/// The second output camera: it draws only the face cutouts, after the
/// avatar, so they are never hidden inside the avatar's head.
#[derive(Component)]
pub struct OverlayCamera;

/// Render layer for things drawn on top of the avatar (the face cutouts).
pub const OVERLAY_LAYER: usize = 1;

#[derive(Component)]
pub(crate) struct KeyLight;

/// The image the avatar is rendered into.
#[derive(Resource)]
pub struct OutputImage {
    pub handle: Handle<Image>,
    pub width: u32,
    pub height: u32,
}

/// Frames per second of the app, for the status bar.
#[derive(Resource, Default)]
pub struct OutputStats {
    pub fps: f32,
    /// Time per frame, in milliseconds.
    pub frame_ms: f32,
}

/// The app window at start-up.
pub fn main_window(settings: &OutputSettings) -> Window {
    Window {
        title: "Snapera Live".into(),
        resolution: (1600, 900).into(),
        present_mode: present_mode(settings.vsync),
        // Keep at most one frame queued for the screen, so what you see (and
        // what OBS captures) is as fresh as possible.
        desired_maximum_frame_latency: std::num::NonZero::new(1),
        ..default()
    }
}

fn clamp_size(o: &OutputSettings) -> (u32, u32) {
    (o.width.clamp(160, 7680), o.height.clamp(120, 4320))
}

pub(crate) fn target_image(width: u32, height: u32) -> Image {
    let mut image = Image::new_target_texture(width, height, TextureFormat::Bgra8UnormSrgb, None);
    // Also allow copying it out (for a virtual camera later).
    image.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    image
}

/// How often the app updates, from the frame cap. It keeps updating while
/// unfocused, so the avatar moves while a game has focus.
pub fn update_mode(fps_cap: u32) -> WinitSettings {
    let mode =
        UpdateMode::reactive_low_power(Duration::from_secs_f64(1.0 / f64::from(fps_cap.max(1))));
    WinitSettings {
        focused_mode: mode,
        unfocused_mode: mode,
    }
}

fn present_mode(vsync: bool) -> PresentMode {
    if vsync {
        PresentMode::AutoVsync
    } else {
        PresentMode::AutoNoVsync
    }
}

pub(crate) fn setup_scene(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    settings: Res<AppSettings>,
) {
    let (width, height) = clamp_size(&settings.output);
    let handle = images.add(target_image(width, height));
    commands.insert_resource(OutputImage {
        handle: handle.clone(),
        width,
        height,
    });
    let target = RenderTarget::Image(ImageRenderTarget {
        handle,
        scale_factor: 1.0,
    });
    commands.spawn((
        OutputCamera,
        Camera3d::default(),
        // Render before the upscaling steps (-2, -1; see `upscale`) and the
        // interface camera (0), which shows this image.
        Camera {
            order: -4,
            ..default()
        },
        target.clone(),
        Msaa::Sample4,
        Transform::from_xyz(0.0, 1.35, 1.7).looking_at(Vec3::new(0.0, 1.3, 0.0), Vec3::Y),
    ));
    // Same view, drawn afterwards on top, with its own depth buffer, showing
    // only the overlay layer.
    commands.spawn((
        OutputCamera,
        OverlayCamera,
        Camera3d::default(),
        Camera {
            order: -3,
            clear_color: ClearColorConfig::None,
            ..default()
        },
        target,
        Msaa::Sample4,
        RenderLayers::layer(OVERLAY_LAYER),
        Transform::from_xyz(0.0, 1.35, 1.7).looking_at(Vec3::new(0.0, 1.3, 0.0), Vec3::Y),
    ));
    commands.spawn((
        KeyLight,
        DirectionalLight {
            illuminance: 10_000.0,
            shadows_enabled: false,
            ..default()
        },
        Transform::default(),
        MtoonSun,
    ));
}

/// The anti-aliasing the settings ask for (`upscale` applies it, since
/// AMD's FSR SDK needs it off on the avatar's camera).
pub(crate) fn msaa_of(o: &OutputSettings) -> Msaa {
    match o.msaa {
        1 => Msaa::Off,
        2 => Msaa::Sample2,
        8 => Msaa::Sample8,
        _ => Msaa::Sample4,
    }
}

/// Where the output's camera stands and looks: in front of the avatar at
/// the settings' height and distance, moved round it and to the side as
/// they say.
pub(crate) fn camera_transform(o: &OutputSettings) -> Transform {
    let side = Vec3::X * o.camera_side.clamp(-5.0, 5.0);
    let target = Vec3::new(0.0, o.camera_height - 0.05, 0.0) + side;
    let round = Quat::from_euler(EulerRot::YXZ, o.camera_yaw.clamp(-180.0, 180.0).to_radians(), -o.camera_pitch.clamp(-80.0, 80.0).to_radians(), 0.0);
    let eye = target + round * Vec3::new(0.0, 0.05, o.camera_distance.max(0.1));
    Transform::from_translation(eye).looking_at(target, Vec3::Y)
}

fn background(o: &OutputSettings) -> Color {
    if o.transparent {
        // Nothing at all: what's drawn over it comes out with its own
        // coverage as alpha (premultiplied).
        return Color::NONE;
    }
    let [r, g, b] = o.background;
    Color::srgb_u8(r, g, b)
}

type CameraParts = (
    &'static mut Camera,
    &'static mut Transform,
    &'static mut Projection,
    Has<OverlayCamera>,
);
type LightParts = (&'static mut DirectionalLight, &'static mut Transform);

#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_output(
    settings: Res<AppSettings>,
    mut winit: ResMut<WinitSettings>,
    mut ambient: ResMut<GlobalAmbientLight>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
    mut images: ResMut<Assets<Image>>,
    mut output_image: ResMut<OutputImage>,
    mut cameras: Query<CameraParts, With<OutputCamera>>,
    mut lights: Query<LightParts, (With<KeyLight>, Without<OutputCamera>)>,
    mut started: Local<bool>,
) {
    if !settings.is_changed() && *started {
        return;
    }
    *started = true;
    let o = &settings.output;

    let wanted = update_mode(o.fps_cap);
    if winit.focused_mode != wanted.focused_mode {
        *winit = wanted;
    }

    let (width, height) = clamp_size(o);
    if (width, height) != (output_image.width, output_image.height) {
        if let Some(image) = images.get_mut(&output_image.handle) {
            image.resize(Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            });
        }
        output_image.width = width;
        output_image.height = height;
    }

    if let Ok(mut window) = windows.single_mut() {
        let present = present_mode(o.vsync);
        if window.present_mode != present {
            window.present_mode = present;
        }
    }

    // The overlay camera only draws the face cutouts: with none to draw, it
    // is switched off instead of running an empty render pass every frame.
    let c = &settings.cutouts;
    let cutouts_shown = c.enabled && (c.eyes || c.mouth);
    for (mut camera, mut transform, mut projection, overlay) in &mut cameras {
        // (Raw camera: the webcam's picture is the output, see `rawcam`.)
        let active = (!overlay || cutouts_shown) && !o.raw_camera;
        if camera.is_active != active {
            camera.is_active = active;
        }
        camera.clear_color = if overlay {
            ClearColorConfig::None
        } else {
            ClearColorConfig::Custom(background(o))
        };
        *transform = camera_transform(o);
        if let Projection::Perspective(perspective) = projection.as_mut() {
            perspective.fov = o.camera_fov.clamp(5.0, 120.0).to_radians();
        }
    }

    for (mut light, mut transform) in &mut lights {
        light.illuminance = o.light_intensity.max(0.0);
        let [r, g, b] = o.light_color;
        light.color = Color::srgb_u8(r, g, b);
        light.shadows_enabled = o.shadows;
        *transform = Transform::from_rotation(Quat::from_euler(
            EulerRot::YXZ,
            o.light_yaw.to_radians(),
            -o.light_pitch.to_radians(),
            0.0,
        ));
    }

    ambient.brightness = o.ambient.max(0.0);
}

/// Start time of the previous frame, for the frame cap.
#[derive(Resource)]
struct FrameLimiter {
    last: std::time::Instant,
}

/// Holds the app to the frame cap. Frames are also drawn on demand (mouse
/// movement, a new tracking result), which on their own could run far past
/// the cap; this waits out the rest of the frame interval when needed.
fn limit_frame_rate(settings: Res<AppSettings>, mut limiter: ResMut<FrameLimiter>) {
    let interval = Duration::from_secs_f64(1.0 / f64::from(settings.output.fps_cap.max(1)));
    let elapsed = limiter.last.elapsed();
    if elapsed < interval {
        std::thread::sleep(interval - elapsed);
    }
    limiter.last = std::time::Instant::now();
}

/// How long the numbers shown are averaged over: long enough to hold still
/// and be read, short enough to follow a change.
const STATS_EVERY: f32 = 0.5;

/// The average frame time over what `frames` took in all, as (frames per
/// second, milliseconds per frame).
fn average(frames: u32, seconds: f32) -> (f32, f32) {
    let frames = frames.max(1) as f32;
    (frames / seconds.max(1e-6), seconds * 1000.0 / frames)
}

fn measure_fps(time: Res<Time<Real>>, mut stats: ResMut<OutputStats>, mut window: Local<(u32, f32)>) {
    window.0 += 1;
    window.1 += time.delta_secs();
    if window.1 >= STATS_EVERY {
        (stats.fps, stats.frame_ms) = average(window.0, window.1);
        *window = (0, 0.0);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn averages_the_frame_time() {
        // 30 frames in half a second: 60 a second, 16.7 ms each.
        let (fps, ms) = super::average(30, 0.5);
        assert!((fps - 60.0).abs() < 1e-3 && (ms - 16.6667).abs() < 1e-3, "{fps} {ms}");
        // (Nothing divides by zero before the first frame is counted.)
        assert!(super::average(0, 0.0).0.is_finite());
    }

    use super::*;

    #[test]
    fn systems_have_no_conflicts() {
        crate::system_check::assert_valid((setup_scene, apply_output, measure_fps, limit_frame_rate));
    }
}
