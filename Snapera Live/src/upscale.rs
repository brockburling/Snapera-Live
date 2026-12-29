//! Performance modes: the avatar is rendered smaller than the output, then
//! brought up to the output's size with FSR 1 (see `upscale.wgsl`). The
//! output image (what the preview, the OBS window and the Snapera Camera
//! show) keeps its full resolution; only the 3D rendering gets cheaper.
//!
//! At "Native" none of this runs: the avatar renders straight into the
//! output image, exactly as without this module.
//!
//! How (FSR 1): the output cameras render into a small image; a 2D camera
//! draws a quad with that image through the upsampling shader into a
//! full-size image; a second one sharpens that into the output image.
//!
//! With AMD's FSR SDK (`fsr_sdk`: FSR 4 or 3.1) the avatar is rendered
//! small the same way, AMD's library makes the full-size picture inside
//! the avatar camera's own frame, and one 2D camera copies it into the
//! output image. The face cutouts are then drawn straight onto the output
//! image, at full size.

use bevy::asset::{load_internal_asset, uuid_handle};
use bevy::camera::visibility::RenderLayers;
use bevy::camera::{ImageRenderTarget, RenderTarget};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, Extent3d};
use bevy::shader::ShaderRef;
use bevy::sprite_render::{Material2d, Material2dPlugin};

use bevy::core_pipeline::prepass::{DepthPrepass, MotionVectorPrepass};
use bevy::diagnostic::FrameCount;
use bevy::render::camera::{MipBias, TemporalJitter};
use bevy::render::render_resource::{TextureDimension, TextureFormat, TextureUsages};
use bevy::render::renderer::RenderAdapterInfo;

use crate::dlss;
use crate::fsr_sdk::{self, FsrStatus, FsrUpscale};
use crate::output::{OutputCamera, OutputImage, OverlayCamera, target_image};
use crate::persist::AppSettings;
use crate::settings::{RenderScale, Upscaler};

const UPSCALE_SHADER: Handle<Shader> = uuid_handle!("6f1f4b0e-7d0c-4f55-9a3e-2b8f0c1d5a71");

/// Render layers seen only by the two upscaling cameras.
const EASU_LAYER: usize = 2;
const RCAS_LAYER: usize = 3;

pub struct UpscalePlugin;

impl Plugin for UpscalePlugin {
    fn build(&self, app: &mut App) {
        load_internal_asset!(app, UPSCALE_SHADER, "upscale.wgsl", Shader::from_wgsl);
        app.add_plugins(Material2dPlugin::<UpscaleMaterial>::default())
            .init_resource::<UpscaleInfo>()
            .add_systems(Startup, setup.after(crate::output::setup_scene))
            .add_systems(Update, (apply, jitter_view).chain().after(crate::output::apply_output))
            .add_systems(Last, closed_properly);
    }
}

/// Snapera being closed in the ordinary way isn't its upscaler failing to
/// start. The "starting" note (`fsr_sdk::guard`) is only cleared once DLSS
/// or AMD's SDK has run for a few seconds, so closing Snapera sooner than
/// that (or with nothing drawn, as with Raw camera on) left the note
/// behind, and the next start took it for a crash and went back to FSR 1.
/// Closing clears it; only a crash or a hang leaves it now.
fn closed_properly(mut exits: MessageReader<AppExit>) {
    if exits.read().next().is_some() && fsr_sdk::guard::failed_last_time() {
        fsr_sdk::guard::passed();
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub(crate) struct UpscaleMaterial {
    /// Source size in pixels (x, y), sharpening strength (z), mode (w: 0 =
    /// upsample, 1 = sharpen, 2 = copy, 3 = copy with the kept alpha).
    #[uniform(0)]
    params: Vec4,
    #[texture(1)]
    source: Handle<Image>,
    /// The output's alpha for mode 3 (see `alpha`).
    #[texture(2)]
    alpha: Handle<Image>,
}

impl Material2d for UpscaleMaterial {
    fn fragment_shader() -> ShaderRef {
        UPSCALE_SHADER.into()
    }
}

/// One of the two upscaling steps: its camera and its quad.
#[derive(Component)]
struct UpscaleStep;

/// The second step (sharpening), which only FSR 1 uses.
#[derive(Component)]
struct SharpenStep;

/// How the output is being made right now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    /// Rendered at the output's size.
    #[default]
    Native,
    Fsr1,
    /// AMD's FSR SDK (FSR 4 or 3.1).
    Sdk,
    /// NVIDIA DLSS.
    Dlss,
}

/// What the Output section shows about upscaling.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct UpscaleInfo {
    pub mode: Mode,
    /// Why AMD's FSR SDK isn't in use though it's chosen (FSR 1 is, then).
    pub sdk_note: Option<String>,
    /// AMD's upscaler in use ("FSR 3.1.6"), once it runs.
    pub sdk_version: Option<String>,
    /// What DLSS needs here and what's there (looked at while it's chosen).
    pub dlss: dlss::DlssNeeds,
    /// The DLSS library's version ("310.4.0"), while DLSS runs.
    pub dlss_version: Option<String>,
}

#[derive(Resource)]
struct Upscale {
    /// What the avatar is rendered into, smaller than the output.
    render: Handle<Image>,
    /// Upsampled, before sharpening (output size).
    mid: Handle<Image>,
    /// Where AMD's FSR SDK writes the full-size picture.
    sdk_out: Handle<Image>,
    /// The output's alpha, kept beside an upscaler that has none.
    alpha: Handle<Image>,
    easu: Handle<UpscaleMaterial>,
    rcas: Handle<UpscaleMaterial>,
    /// (mode, render scale, sharpness, MSAA, output width, output height,
    /// transparent) in effect.
    applied: Option<(Mode, RenderScale, u32, u32, u32, u32, bool)>,
    /// Frames AMD's upscaler had made when it was last switched on.
    sdk_started_at: u64,
    /// The frame DLSS was last switched on at.
    dlss_started_at: u32,
    /// NVIDIA's library is beside the program (looked for now and then).
    dlss_library: bool,
    /// Its version, read once DLSS runs.
    dlss_version: Option<String>,
}

/// An image AMD's library can write into: linear, 16 bits a channel.
fn sdk_image(width: u32, height: u32) -> Image {
    let mut image = Image::new_fill(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0; 8],
        TextureFormat::Rgba16Float,
        default(),
    );
    // (Only ever on the graphics card: no copy of it beside.)
    image.data = None;
    image.texture_descriptor.usage = TextureUsages::STORAGE_BINDING | TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST;
    image
}

/// The size the avatar is rendered at, for an output size and scale.
pub fn render_size(width: u32, height: u32, scale: RenderScale) -> (u32, u32) {
    let f = scale.factor();
    // Even sizes, and never tiny.
    let part = |v: u32| (((v as f32 * f / 2.0).round() as u32) * 2).clamp(16, v.max(16));
    (part(width), part(height))
}

/// A picture nothing uses right now.
const UNUSED: (u32, u32) = (16, 16);

/// How big each picture of an upscaler has to be: what the avatar is
/// rendered into, the middle one, AMD's, and the kept alpha. `small`: the
/// size it's rendered at. (They're kept on the graphics card: 60 MB of them
/// at 1440p, so none is bigger than it has to be.)
fn picture_sizes(mode: Mode, small: (u32, u32), full: (u32, u32), transparent: bool) -> [(u32, u32); 4] {
    let when = |used: bool, size: (u32, u32)| if used { size } else { UNUSED };
    [
        when(matches!(mode, Mode::Fsr1 | Mode::Sdk), small),
        when(matches!(mode, Mode::Fsr1 | Mode::Dlss), full),
        when(mode == Mode::Sdk, full),
        when(transparent && matches!(mode, Mode::Sdk | Mode::Dlss), full),
    ]
}

/// Sharpening strength for the shader, from the 0..1 setting (as FSR: each
/// step down halves it; 0 still sharpens a little).
fn sharpen_strength(sharpness: f32) -> f32 {
    (-2.0 * (1.0 - sharpness.clamp(0.0, 1.0))).exp2()
}

fn image_target(handle: &Handle<Image>) -> RenderTarget {
    RenderTarget::Image(ImageRenderTarget {
        handle: handle.clone(),
        scale_factor: 1.0,
    })
}

fn setup(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<UpscaleMaterial>>,
    output: Res<OutputImage>,
) {
    // (`apply` makes them bigger when they're used.)
    let render = images.add(target_image(UNUSED.0, UNUSED.1));
    let mid = images.add(target_image(UNUSED.0, UNUSED.1));
    let sdk_out = images.add(sdk_image(UNUSED.0, UNUSED.1));
    let alpha = images.add(crate::alpha::alpha_image(UNUSED.0, UNUSED.1));
    let size = Vec2::new(output.width as f32, output.height as f32);
    let easu = materials.add(UpscaleMaterial {
        params: size.extend(1.0).extend(0.0),
        source: render.clone(),
        alpha: alpha.clone(),
    });
    let rcas = materials.add(UpscaleMaterial {
        params: size.extend(1.0).extend(1.0),
        source: mid.clone(),
        alpha: alpha.clone(),
    });
    let quad = meshes.add(Rectangle::new(1.0, 1.0));
    // Two steps, each a camera that sees only its own quad, after the
    // output cameras (-4, -3) and before the interface (0).
    for (layer, order, material, target) in [
        (EASU_LAYER, -2, &easu, image_target(&mid)),
        (RCAS_LAYER, -1, &rcas, image_target(&output.handle)),
    ] {
        let mut camera = commands.spawn((
            UpscaleStep,
            Camera2d,
            Camera {
                order,
                is_active: false,
                ..default()
            },
            target,
            Msaa::Off,
            RenderLayers::layer(layer),
        ));
        if layer == RCAS_LAYER {
            camera.insert(SharpenStep);
        }
        commands.spawn((
            UpscaleStep,
            Mesh2d(quad.clone()),
            MeshMaterial2d(material.clone()),
            Transform::from_scale(size.extend(1.0)),
            RenderLayers::layer(layer),
        ));
    }
    commands.insert_resource(Upscale {
        render,
        mid,
        sdk_out,
        alpha,
        easu,
        rcas,
        applied: None,
        sdk_started_at: 0,
        dlss_started_at: 0,
        dlss_library: dlss::library_present(),
        dlss_version: None,
    });
}

/// Which way the output is made, and why not AMD's SDK if that was asked for.
fn choose_mode(
    o: &crate::settings::OutputSettings,
    vulkan: bool,
    sdk: &fsr_sdk::FsrState,
    dlss_available: bool,
) -> (Mode, Option<String>) {
    if o.render_scale == RenderScale::Native {
        return (Mode::Native, None);
    }
    if o.upscaler == Upscaler::Dlss {
        if dlss::dry_run() {
            return (Mode::Dlss, None);
        }
        let note = if !dlss::built_in() {
            Some("This build of Snapera Live doesn't include DLSS. Using FSR 1.")
        } else if !vulkan {
            Some("It needs the Vulkan renderer: close Snapera Live and start it again. Using FSR 1 until then.")
        } else if !dlss_available {
            Some(
                "DLSS isn't available here: it needs a GeForce RTX card, a current driver, and nvngx_dlss.dll \
                 beside the Snapera Live program. Using FSR 1.",
            )
        } else {
            None
        };
        return (if note.is_some() { Mode::Fsr1 } else { Mode::Dlss }, note.map(str::to_owned));
    }
    if o.upscaler != Upscaler::FsrSdk {
        return (Mode::Fsr1, None);
    }
    if fsr_sdk::dry_run() {
        return (Mode::Sdk, None);
    }
    let note = if let Some(why) = &sdk.failed {
        Some(format!("{why}. Using FSR 1."))
    } else if !fsr_sdk::dlls_present() {
        Some(format!(
            "AMD's FSR files aren't in {} yet. Using FSR 1.",
            fsr_sdk::dll_folder().display()
        ))
    } else if !vulkan {
        Some("It needs the Vulkan renderer: close Snapera Live and start it again. Using FSR 1 until then.".to_owned())
    } else {
        None
    };
    (if note.is_some() { Mode::Fsr1 } else { Mode::Sdk }, note)
}

type OutputCameraParts = (
    Entity,
    &'static mut RenderTarget,
    &'static mut Camera,
    &'static mut Msaa,
    Has<OverlayCamera>,
);

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn apply(
    mut commands: Commands,
    settings: Res<AppSettings>,
    output: Res<OutputImage>,
    adapter: Option<Res<RenderAdapterInfo>>,
    sdk_status: Res<FsrStatus>,
    dlss_available: Res<dlss::DlssAvailable>,
    frame: Res<FrameCount>,
    upscale: Option<ResMut<Upscale>>,
    mut info: ResMut<UpscaleInfo>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<UpscaleMaterial>>,
    mut output_cameras: Query<OutputCameraParts, (With<OutputCamera>, Without<UpscaleStep>)>,
    mut step_cameras: Query<(&mut Camera, &mut RenderTarget, Has<SharpenStep>), With<UpscaleStep>>,
    mut quads: Query<&mut Transform, (With<UpscaleStep>, With<Mesh2d>)>,
) {
    let Some(mut upscale) = upscale else {
        return;
    };
    let o = &settings.output;
    let sdk = sdk_status.state();
    let vulkan = adapter.is_some_and(|a| a.backend == wgpu::Backend::Vulkan);
    let (mode, sdk_note) = choose_mode(o, vulkan, &sdk, dlss_available.0);
    // (Every couple of seconds while DLSS is chosen: it may just have been
    // put there.)
    if o.upscaler == Upscaler::Dlss && frame.0.is_multiple_of(90) {
        upscale.dlss_library = dlss::library_present();
    }
    if mode == Mode::Dlss && upscale.dlss_version.is_none() {
        // (Read once: an empty answer is kept too, so it isn't tried again.)
        upscale.dlss_version = Some(dlss::library_version().unwrap_or_default());
    }
    let new_info = UpscaleInfo {
        dlss_version: upscale.dlss_version.clone().filter(|v| mode == Mode::Dlss && !v.is_empty()),
        mode,
        sdk_note,
        sdk_version: sdk.version.clone().filter(|_| mode == Mode::Sdk),
        dlss: dlss::DlssNeeds {
            built_in: dlss::built_in(),
            library: upscale.dlss_library,
            vulkan,
            available: dlss_available.0,
        },
    };
    if *info != new_info {
        *info = new_info;
    }
    // AMD's upscaler has run for a while: it starts fine on this PC.
    let ran_a_while = match mode {
        Mode::Sdk => sdk.frames > upscale.sdk_started_at + 300,
        Mode::Dlss => frame.0.wrapping_sub(upscale.dlss_started_at) > 300,
        _ => false,
    };
    if ran_a_while && fsr_sdk::guard::failed_last_time() {
        fsr_sdk::guard::passed();
    }

    let msaa = crate::output::msaa_of(o);
    let wanted = (
        mode,
        o.render_scale,
        (o.sharpness.clamp(0.0, 1.0) * 100.0) as u32,
        msaa.samples(),
        output.width,
        output.height,
        o.transparent,
    );
    if upscale.applied == Some(wanted) {
        return;
    }
    let was_sdk = upscale.applied.is_some_and(|a| a.0 == Mode::Sdk);
    let was_dlss = upscale.applied.is_some_and(|a| a.0 == Mode::Dlss);
    upscale.applied = Some(wanted);
    let (w, h) = render_size(output.width, output.height, o.render_scale);
    if mode == Mode::Sdk && !was_sdk {
        // If Snapera dies while AMD's library starts, the next launch knows.
        if !fsr_sdk::dry_run() {
            fsr_sdk::guard::starting();
        }
        upscale.sdk_started_at = sdk.frames;
    }
    if mode == Mode::Dlss && !was_dlss {
        if !dlss::dry_run() {
            fsr_sdk::guard::starting();
        }
        upscale.dlss_started_at = frame.0;
    }

    // The avatar renders small (or straight into the output, at Native).
    let small = if mode == Mode::Native { &output.handle } else { &upscale.render };
    for (entity, mut target, mut camera, mut samples, overlay) in &mut output_cameras {
        // With AMD's SDK or DLSS the face cutouts go straight onto the
        // output, after the copy; otherwise onto the same picture as the
        // avatar. DLSS itself brings the avatar to full size, in a picture
        // of its own (the "mid" one), which is then copied to the output.
        let (to, order) = match (overlay, mode) {
            (true, Mode::Sdk | Mode::Dlss) => (&output.handle, -1),
            (true, _) => (small, -3),
            (false, Mode::Dlss) => (&upscale.mid, -4),
            (false, _) => (small, -4),
        };
        *target = image_target(to);
        if camera.order != order {
            camera.order = order;
        }
        // AMD's upscaler does the anti-aliasing itself, from single samples.
        // The face cutouts' camera too: it draws onto the copy step's
        // picture, which Bevy only shares between cameras that sample alike.
        // (With its own picture, never cleared, the cutouts left trails.)
        let wanted = if matches!(mode, Mode::Sdk | Mode::Dlss) { Msaa::Off } else { msaa };
        if *samples != wanted {
            *samples = wanted;
        }
        if overlay {
            continue;
        }
        // AMD's library and DLSS make a picture with no see-through part:
        // for a transparent output, the alpha is kept beside them.
        if o.transparent && matches!(mode, Mode::Sdk | Mode::Dlss) {
            commands.entity(entity).insert(crate::alpha::KeepAlpha {
                into: upscale.alpha.clone(),
            });
        } else {
            commands.entity(entity).remove::<crate::alpha::KeepAlpha>();
        }
        // What the upscaler before needed comes off first.
        if was_sdk && mode != Mode::Sdk {
            commands
                .entity(entity)
                .remove::<(FsrUpscale, DepthPrepass, MotionVectorPrepass, TemporalJitter, MipBias)>();
        }
        if was_dlss && mode != Mode::Dlss {
            dlss::remove(&mut commands.entity(entity));
        }
        if mode == Mode::Dlss {
            dlss::insert(&mut commands.entity(entity), o.render_scale);
        }
        if mode == Mode::Sdk {
            commands.entity(entity).insert((
                FsrUpscale {
                    output: upscale.sdk_out.clone(),
                    sharpness: o.sharpness,
                    camera_near: 0.1,
                    camera_fov: o.camera_fov.clamp(5.0, 120.0).to_radians(),
                    frame_ms: 33.0,
                    reset: false,
                },
                DepthPrepass,
                MotionVectorPrepass,
                TemporalJitter::default(),
                // Sharper textures, to make up for the smaller rendering.
                MipBias((w as f32 / output.width as f32).log2() - 1.0),
            ));
        }
    }
    for (mut camera, mut target, sharpen) in &mut step_cameras {
        camera.is_active = match mode {
            Mode::Native => false,
            Mode::Fsr1 => true,
            Mode::Sdk | Mode::Dlss => !sharpen,
        };
        // The first step fills the middle image for FSR 1's sharpening, or
        // the output itself when it only copies what AMD's library made.
        if !sharpen {
            *target = image_target(if matches!(mode, Mode::Sdk | Mode::Dlss) {
                &output.handle
            } else {
                &upscale.mid
            });
        }
    }
    let sizes = picture_sizes(mode, (w, h), (output.width, output.height), o.transparent);
    for (handle, (width, height)) in [&upscale.render, &upscale.mid, &upscale.sdk_out, &upscale.alpha].into_iter().zip(sizes) {
        if let Some(image) = images.get_mut(handle)
            && (image.width(), image.height()) != (width, height)
        {
            image.resize(Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            });
        }
    }
    if mode == Mode::Native {
        return;
    }
    let full = Vec2::new(output.width as f32, output.height as f32);
    if let Some(m) = materials.get_mut(&upscale.easu) {
        // (Copying, with the kept alpha for a transparent output.)
        let copy = if o.transparent { 3.0 } else { 2.0 };
        if mode == Mode::Sdk {
            m.params = full.extend(1.0).extend(copy);
            m.source = upscale.sdk_out.clone();
        } else if mode == Mode::Dlss {
            m.params = full.extend(1.0).extend(copy);
            m.source = upscale.mid.clone();
        } else {
            m.params = Vec2::new(w as f32, h as f32).extend(1.0).extend(0.0);
            m.source = upscale.render.clone();
        }
    }
    if let Some(m) = materials.get_mut(&upscale.rcas) {
        m.params = full.extend(sharpen_strength(o.sharpness)).extend(1.0);
    }
    for mut quad in &mut quads {
        quad.scale = full.extend(1.0);
    }
}

/// Each frame with AMD's SDK: shifts the view a little (it builds detail
/// from the differences), and tells it how long the frame took.
fn jitter_view(
    time: Res<Time<Real>>,
    frame: Res<FrameCount>,
    output: Res<OutputImage>,
    settings: Res<AppSettings>,
    mut cameras: Query<(&mut TemporalJitter, &mut FsrUpscale, &Projection), With<OutputCamera>>,
) {
    let (w, _) = render_size(output.width, output.height, settings.output.render_scale);
    for (mut jitter, mut fsr, projection) in &mut cameras {
        jitter.offset = fsr_sdk::jitter(frame.0, w, output.width);
        fsr.frame_ms = time.delta_secs() * 1000.0;
        // (A new size starts AMD's upscaler over by itself.)
        fsr.reset = false;
        if let Projection::Perspective(p) = projection {
            fsr.camera_near = p.near;
            fsr.camera_fov = p.fov;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn systems_have_no_conflicts() {
        crate::system_check::assert_valid((setup, apply, jitter_view, closed_properly));
    }

    #[test]
    fn pictures_are_only_as_big_as_the_upscaler_needs() {
        let (small, full) = ((960, 540), (1920, 1080));
        let sizes = |mode, transparent| picture_sizes(mode, small, full, transparent);
        assert_eq!(sizes(Mode::Native, true), [UNUSED; 4]);
        assert_eq!(sizes(Mode::Fsr1, false), [small, full, UNUSED, UNUSED]);
        assert_eq!(sizes(Mode::Fsr1, true), [small, full, UNUSED, UNUSED]);
        assert_eq!(sizes(Mode::Sdk, false), [small, UNUSED, full, UNUSED]);
        assert_eq!(sizes(Mode::Dlss, true), [UNUSED, full, UNUSED, full]);
    }

    #[test]
    fn render_sizes() {
        assert_eq!(render_size(1280, 720, RenderScale::Native), (1280, 720));
        assert_eq!(render_size(1280, 720, RenderScale::Performance), (640, 360));
        assert_eq!(render_size(1920, 1080, RenderScale::Quality), (1286, 724));
        assert_eq!(render_size(1920, 1080, RenderScale::Balanced), (1132, 638));
        // Never tiny, never odd.
        assert_eq!(render_size(160, 120, RenderScale::Performance), (80, 60));
        assert_eq!(render_size(20, 20, RenderScale::Performance), (16, 16));
    }

    #[test]
    fn sharpness_halves_per_step() {
        assert_eq!(sharpen_strength(1.0), 1.0);
        assert!((sharpen_strength(0.5) - 0.5).abs() < 1e-6);
        assert!((sharpen_strength(0.0) - 0.25).abs() < 1e-6);
    }

    #[test]
    fn picks_the_upscaler() {
        use crate::settings::OutputSettings;
        let ok = fsr_sdk::FsrState::default();
        let native = OutputSettings::default();
        assert_eq!(choose_mode(&native, true, &ok, false).0, Mode::Native);
        let fsr1 = OutputSettings { render_scale: RenderScale::Performance, ..OutputSettings::default() };
        assert_eq!(choose_mode(&fsr1, true, &ok, false), (Mode::Fsr1, None));
        // AMD's SDK asked for, but it can't run here (it failed, or no
        // Vulkan, or its files aren't there): FSR 1, with the reason.
        let sdk = OutputSettings { upscaler: Upscaler::FsrSdk, ..fsr1 };
        let failed = fsr_sdk::FsrState { failed: Some("It broke".into()), ..ok.clone() };
        let (mode, note) = choose_mode(&sdk, true, &failed, false);
        assert_eq!(mode, Mode::Fsr1);
        assert_eq!(note.as_deref(), Some("It broke. Using FSR 1."));
        let (mode, note) = choose_mode(&sdk, false, &ok, false);
        assert_eq!(mode, Mode::Fsr1);
        assert!(note.is_some());
        // Native never upscales, whatever is chosen.
        let sdk_native = OutputSettings { upscaler: Upscaler::FsrSdk, ..OutputSettings::default() };
        assert_eq!(choose_mode(&sdk_native, true, &ok, true), (Mode::Native, None));
        // DLSS: only in a build that has it, on Vulkan, on a card that can.
        let dlss_asked = OutputSettings { upscaler: Upscaler::Dlss, ..fsr1 };
        let (mode, note) = choose_mode(&dlss_asked, true, &ok, true);
        if dlss::built_in() {
            assert_eq!((mode, note), (Mode::Dlss, None));
        } else {
            assert_eq!(mode, Mode::Fsr1);
            assert!(note.is_some_and(|n| n.contains("doesn't include DLSS")));
        }
        for (vulkan, available) in [(false, true), (true, false)] {
            let (mode, note) = choose_mode(&dlss_asked, vulkan, &ok, available);
            assert_eq!(mode, Mode::Fsr1);
            assert!(note.is_some());
        }
    }

    /// The shader is valid WGSL (as far as can be told without a graphics
    /// card): it parses and passes naga's checks.
    #[test]
    fn the_shader_is_valid() {
        let source = include_str!("upscale.wgsl").replace("#{MATERIAL_BIND_GROUP}", "2");
        let module = naga::front::wgsl::parse_str(&source).unwrap_or_else(|e| panic!("{}", e.emit_to_string(&source)));
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::empty())
            .validate(&module)
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert!(module.entry_points.iter().any(|e| e.name == "fragment"));
    }
}
