//! AMD's FSR SDK: temporal upscaling with FSR 4 (machine learning, on
//! Radeon cards that support it) or FSR 3.1 (every other card). AMD's own
//! library picks the version; Snapera shows which one is running.
//!
//! The avatar is rendered small (as for FSR 1, see `upscale`), with a tiny
//! shift of the view each frame (jitter), plus its depth and how each pixel
//! moved since the last frame. AMD's library builds the full-size picture
//! from those over several frames.
//!
//! It needs:
//! - the Vulkan renderer (Snapera starts on it when this upscaler is chosen);
//! - AMD's signed DLLs in `assets/fsr` (`amd_fidelityfx_loader_vk.dll` and
//!   `amd_fidelityfx_upscaler_vk.dll`, from AMD's FidelityFX-SDK). They talk
//!   to the graphics card directly, in the middle of Bevy's frame.
//!
//! Anything going wrong (no DLLs, not Vulkan, an error from the library)
//! turns it off and says why; `upscale` then uses FSR 1 instead. If Snapera
//! crashed while it was starting, the next start turns it off (`guard`).

use std::ffi::{CStr, c_char, c_void};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use ash::vk::Handle as _;
use bevy::core_pipeline::core_3d::graph::{Core3d, Node3d};
use bevy::core_pipeline::prepass::ViewPrepassTextures;
use bevy::ecs::query::QueryItem;
use bevy::prelude::*;
use bevy::render::camera::TemporalJitter;
use bevy::render::extract_component::{ExtractComponent, ExtractComponentPlugin};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_graph::{NodeRunError, RenderGraphContext, RenderGraphExt, RenderLabel, ViewNode, ViewNodeRunner};
use bevy::render::renderer::{RenderContext, RenderDevice};
use bevy::render::texture::GpuImage;
use bevy::render::view::ViewTarget;
use bevy::render::{RenderApp, render_resource::TextureFormat};
use wgpu::hal::api::Vulkan;

/// A developer check (`SNAPERA_FSR_DRY_RUN=1`): everything Snapera does for
/// AMD's upscaler, without AMD's library, so it can be looked at on a PC
/// that can't run it. The output is the small picture, enlarged by FSR 1's
/// first step; with `=mask`, the mask of see-through things instead.
pub fn dry_run() -> bool {
    std::env::var_os("SNAPERA_FSR_DRY_RUN").is_some()
}

fn dry_run_shows_mask() -> bool {
    std::env::var("SNAPERA_FSR_DRY_RUN").is_ok_and(|v| v == "mask")
}

/// AMD's files, inside the assets folder.
pub const DLL_FOLDER: &str = "fsr";
pub const LOADER_DLL: &str = "amd_fidelityfx_loader_vk.dll";
pub const UPSCALER_DLL: &str = "amd_fidelityfx_upscaler_vk.dll";

// --- AMD's API, as in ffx_api.h and ffx_upscale.h (SDK 2.4.0) -------------

const TYPE_CREATE_UPSCALE: u64 = 0x0001_0000;
const TYPE_DISPATCH_UPSCALE: u64 = 0x0001_0001;
const TYPE_CREATE_UPSCALE_VERSION: u64 = 0x0001_000b;
const TYPE_BACKEND_VK: u64 = 0x0100_0003;
const TYPE_QUERY_PROVIDER_VERSION: u64 = 6;
/// FFX_UPSCALER_VERSION: 4.1.2.
const UPSCALER_VERSION: u32 = (4 << 22) | (1 << 12) | 2;

const FLAG_DEPTH_INVERTED: u32 = 1 << 3;
const FLAG_DEPTH_INFINITE: u32 = 1 << 4;
const FLAG_AUTO_EXPOSURE: u32 = 1 << 5;

const RESOURCE_TEXTURE2D: u32 = 2;
const USAGE_READ_ONLY: u32 = 0;
const USAGE_UAV: u32 = 1 << 1;
const USAGE_DEPTHTARGET: u32 = 1 << 2;
const STATE_UNORDERED_ACCESS: u32 = 1 << 1;
const STATE_COMPUTE_READ: u32 = 1 << 2;

#[repr(C)]
struct Header {
    ty: u64,
    next: *mut Header,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Dimensions {
    width: u32,
    height: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Coords {
    x: f32,
    y: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ResourceDescription {
    ty: u32,
    format: u32,
    width: u32,
    height: u32,
    depth: u32,
    mip_count: u32,
    flags: u32,
    usage: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Resource {
    resource: *mut c_void,
    description: ResourceDescription,
    state: u32,
}

impl Resource {
    const NONE: Self = Self {
        resource: std::ptr::null_mut(),
        description: ResourceDescription {
            ty: 0,
            format: 0,
            width: 0,
            height: 0,
            depth: 0,
            mip_count: 0,
            flags: 0,
            usage: 0,
        },
        state: 0,
    };
}

#[repr(C)]
struct VkDeviceContext {
    device: *mut c_void,
    physical_device: *mut c_void,
    device_proc_addr: *const c_void,
}

#[repr(C)]
struct CreateBackendVk {
    header: Header,
    device_context: VkDeviceContext,
}

#[repr(C)]
struct CreateUpscale {
    header: Header,
    flags: u32,
    max_render_size: Dimensions,
    max_upscale_size: Dimensions,
    message: Option<unsafe extern "C" fn(u32, *const u16)>,
}

#[repr(C)]
struct CreateUpscaleVersion {
    header: Header,
    version: u32,
}

#[repr(C)]
struct DispatchUpscale {
    header: Header,
    command_list: *mut c_void,
    color: Resource,
    depth: Resource,
    motion_vectors: Resource,
    exposure: Resource,
    reactive: Resource,
    transparency_and_composition: Resource,
    output: Resource,
    jitter_offset: Coords,
    motion_vector_scale: Coords,
    render_size: Dimensions,
    upscale_size: Dimensions,
    enable_sharpening: bool,
    sharpness: f32,
    frame_time_delta: f32,
    pre_exposure: f32,
    reset: bool,
    camera_near: f32,
    camera_far: f32,
    camera_fov_angle_vertical: f32,
    view_space_to_meters_factor: f32,
    flags: u32,
}

#[repr(C)]
struct QueryProviderVersion {
    header: Header,
    version_id: u64,
    version_name: *const c_char,
}

type CreateContextFn = unsafe extern "C" fn(*mut *mut c_void, *mut Header, *const c_void) -> u32;
type DestroyContextFn = unsafe extern "C" fn(*mut *mut c_void, *const c_void) -> u32;
type QueryFn = unsafe extern "C" fn(*mut *mut c_void, *mut Header) -> u32;
type DispatchFn = unsafe extern "C" fn(*mut *mut c_void, *const Header) -> u32;

/// The five functions of AMD's loader DLL that Snapera uses.
#[derive(Clone, Copy)]
struct Api {
    create_context: CreateContextFn,
    destroy_context: DestroyContextFn,
    query: QueryFn,
    dispatch: DispatchFn,
}

fn return_code(code: u32) -> &'static str {
    match code {
        0 => "ok",
        1 => "an error",
        2 => "a request it doesn't know",
        3 => "an error from the graphics driver",
        4 => "no upscaler for this graphics card (is amd_fidelityfx_upscaler_vk.dll there?)",
        5 => "out of memory",
        6 => "a wrong parameter",
        7 => "a request this version is too old for",
        _ => "an unknown error",
    }
}

/// The folder AMD's DLLs are looked for in.
pub fn dll_folder() -> PathBuf {
    snapera_shared::paths::assets_dir().join(DLL_FOLDER)
}

/// Whether both of AMD's files are there.
pub fn dlls_present() -> bool {
    let dir = dll_folder();
    dir.join(LOADER_DLL).is_file() && dir.join(UPSCALER_DLL).is_file()
}

#[cfg(windows)]
fn load_api() -> Result<Api, String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    if !dlls_present() {
        return Err(format!(
            "AMD's FSR files aren't in {} ({LOADER_DLL} and {UPSCALER_DLL})",
            dll_folder().display()
        ));
    }
    let path = dll_folder().join(LOADER_DLL);
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    // SAFETY: a null-terminated path; the library stays loaded for good.
    let module = unsafe { LoadLibraryW(wide.as_ptr()) };
    if module.is_null() {
        return Err(format!("Windows couldn't load {}", path.display()));
    }
    let find = |name: &'static [u8]| -> Result<unsafe extern "system" fn() -> isize, String> {
        // SAFETY: `name` is null-terminated.
        unsafe { GetProcAddress(module, name.as_ptr()) }
            .ok_or_else(|| format!("{LOADER_DLL} has no {}", String::from_utf8_lossy(&name[..name.len() - 1])))
    };
    // SAFETY: these are the functions' types in AMD's ffx_api.h.
    unsafe {
        Ok(Api {
            create_context: std::mem::transmute::<unsafe extern "system" fn() -> isize, CreateContextFn>(find(
                b"ffxCreateContext\0",
            )?),
            destroy_context: std::mem::transmute::<unsafe extern "system" fn() -> isize, DestroyContextFn>(find(
                b"ffxDestroyContext\0",
            )?),
            query: std::mem::transmute::<unsafe extern "system" fn() -> isize, QueryFn>(find(b"ffxQuery\0")?),
            dispatch: std::mem::transmute::<unsafe extern "system" fn() -> isize, DispatchFn>(find(b"ffxDispatch\0")?),
        })
    }
}

#[cfg(not(windows))]
fn load_api() -> Result<Api, String> {
    Err("AMD's FSR SDK is only available on Windows".into())
}

// --- What the app sees -------------------------------------------------------

/// How the SDK upscaler is doing, shared by the app and the renderer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FsrState {
    /// It gave up (until the next start): why.
    pub failed: Option<String>,
    /// The upscaler in use, as AMD names it ("FSR 3.1.6"), once it runs.
    pub version: Option<String>,
    /// Frames upscaled so far.
    pub frames: u64,
}

#[derive(Resource, Clone, Default)]
pub struct FsrStatus(Arc<Mutex<FsrState>>);

impl FsrStatus {
    fn lock(&self) -> MutexGuard<'_, FsrState> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn state(&self) -> FsrState {
        self.lock().clone()
    }

    fn fail(&self, why: String) {
        let mut s = self.lock();
        if s.failed.is_none() {
            warn!("FSR SDK: {why}. Using FSR 1 instead.");
            s.failed = Some(why);
        }
    }
}

/// On the output camera while the SDK upscaler is on.
#[derive(Component, Clone, ExtractComponent)]
pub struct FsrUpscale {
    /// Where the full-size picture goes (an `Rgba16Float` image AMD's
    /// library can write to).
    pub output: Handle<Image>,
    /// 0 to 1.
    pub sharpness: f32,
    pub camera_near: f32,
    /// Vertical field of view, radians.
    pub camera_fov: f32,
    /// Time since the last frame, milliseconds.
    pub frame_ms: f32,
    /// Start over (the picture changed completely).
    pub reset: bool,
}

/// The view's shift for a frame, in pixels (-0.5 to 0.5), as AMD recommends:
/// a Halton sequence, longer the more the picture is enlarged.
pub fn jitter(frame: u32, render_width: u32, output_width: u32) -> Vec2 {
    let ratio = output_width.max(1) as f32 / render_width.max(1) as f32;
    let phases = ((8.0 * ratio * ratio).round() as u32).max(1);
    let index = frame % phases + 1;
    Vec2::new(halton(index, 2) - 0.5, halton(index, 3) - 0.5)
}

fn halton(mut index: u32, base: u32) -> f32 {
    let mut f = 1.0;
    let mut result = 0.0;
    while index > 0 {
        f /= base as f32;
        result += f * (index % base) as f32;
        index /= base;
    }
    result
}

/// Remembers that the SDK upscaler is starting, so a crash while it starts
/// is noticed at the next launch (which then turns it off).
pub mod guard {
    use std::path::PathBuf;

    fn marker() -> PathBuf {
        snapera_shared::paths::settings_file(snapera_shared::paths::App::Live).with_file_name("fsr-starting")
    }

    /// True if the last attempt never got as far as `passed`.
    pub fn failed_last_time() -> bool {
        marker().exists()
    }

    pub fn starting() {
        let path = marker();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, "Snapera Live was starting AMD's FSR SDK.\n");
    }

    pub fn passed() {
        let _ = std::fs::remove_file(marker());
    }
}

pub struct FsrSdkPlugin;

impl Plugin for FsrSdkPlugin {
    fn build(&self, app: &mut App) {
        let status = FsrStatus::default();
        app.insert_resource(status.clone())
            .add_plugins(ExtractComponentPlugin::<FsrUpscale>::default());
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .insert_resource(status)
            .init_resource::<Runtime>()
            .add_render_graph_node::<ViewNodeRunner<FsrNode>>(Core3d, FsrLabel)
            .add_render_graph_node::<ViewNodeRunner<SolidCopyNode>>(Core3d, SolidCopyLabel)
            .add_render_graph_edges(
                Core3d,
                (Node3d::MainTransmissivePass, SolidCopyLabel, Node3d::MainTransparentPass),
            )
            .add_render_graph_edges(Core3d, (Node3d::EndMainPassPostProcessing, FsrLabel, Node3d::Upscaling));
    }
}

// --- The renderer's side ------------------------------------------------------

/// AMD's upscaler, once created, and what it was created for.
struct Context {
    api: Api,
    context: *mut c_void,
    render: UVec2,
    output: UVec2,
}

impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: the context came from `create_context` of the same library.
        unsafe { (self.api.destroy_context)(&mut self.context, std::ptr::null()) };
    }
}

#[derive(Resource, Default)]
struct Runtime(Mutex<RuntimeInner>);

#[derive(Default)]
struct RuntimeInner {
    api: Option<Api>,
    context: Option<Context>,
    mask: Option<MaskParts>,
}

// SAFETY: the context pointer is only used on the render thread, under the mutex.
unsafe impl Send for RuntimeInner {}

#[derive(Debug, Hash, PartialEq, Eq, Clone, RenderLabel)]
struct FsrLabel;

#[derive(Default)]
struct FsrNode;

// --- See-through things ---------------------------------------------------
//
// AMD's upscaler follows each pixel by its depth and movement, which only
// solid things have. See-through ones (keyboard keys over their backlight,
// glass, an avatar's blended parts) are drawn on top without either, and the
// upscaler then keeps the wrong history for them: a keyboard's dark keys
// turned into its plain blue glow. AMD's answer is a mask of those pixels,
// where it trusts the new frame instead. Snapera makes the mask by keeping a
// copy of the picture from before the see-through things are drawn, and
// marking what differs afterwards.

/// The most a pixel is marked (AMD advises staying under 1).
const MASK_MOST: f32 = 0.9;
/// How fast the mark grows with the difference (0 to 1 per color).
const MASK_GAIN: f32 = 12.0;

const MASK_SHADER: &str = "
@group(0) @binding(0) var everything: texture_2d<f32>;
@group(0) @binding(1) var solid_only: texture_2d<f32>;

@vertex
fn vertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    // One triangle that covers the picture.
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fragment(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let here = vec2<i32>(at.xy);
    let d = abs(textureLoad(everything, here, 0).rgb - textureLoad(solid_only, here, 0).rgb);
    let m = min(max(d.r, max(d.g, d.b)) * MASK_GAIN, MASK_MOST);
    return vec4<f32>(m, m, m, 1.0);
}
";

fn mask_shader() -> String {
    MASK_SHADER
        .replace("MASK_GAIN", &format!("{MASK_GAIN:?}"))
        .replace("MASK_MOST", &format!("{MASK_MOST:?}"))
}

/// The copy of the picture before see-through things, the mask, and what
/// draws it. Made again when the picture's size or kind changes.
struct MaskParts {
    size: UVec2,
    format: TextureFormat,
    solid: wgpu::Texture,
    mask: wgpu::Texture,
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
}

impl MaskParts {
    fn new(device: &wgpu::Device, size: UVec2, format: TextureFormat) -> Self {
        let texture = |label, format, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: size.x,
                    height: size.y,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        use wgpu::TextureUsages as U;
        let solid = texture("fsr_solid_only", format, U::COPY_DST | U::TEXTURE_BINDING);
        // (For the developer check, the mask is the picture's own kind, so
        // it can be copied onto the picture and looked at.)
        let mask_format = if dry_run_shows_mask() { format } else { TextureFormat::R8Unorm };
        let mask = texture(
            "fsr_see_through_mask",
            mask_format,
            U::RENDER_ATTACHMENT | U::TEXTURE_BINDING,
        );
        let entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("fsr_mask_layout"),
            entries: &[entry(0), entry(1)],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("fsr_mask_shader"),
            source: wgpu::ShaderSource::Wgsl(mask_shader().into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("fsr_mask_pipeline_layout"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("fsr_mask_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fragment"),
                compilation_options: Default::default(),
                targets: &[Some(mask_format.into())],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview: None,
            cache: None,
        });
        Self {
            size,
            format,
            solid,
            mask,
            layout,
            pipeline,
        }
    }

    fn fits(&self, color: &wgpu::Texture) -> bool {
        self.size == UVec2::new(color.width(), color.height()) && self.format == color.format()
    }

    /// Marks what the see-through things changed in `color`.
    fn draw(&self, device: &wgpu::Device, encoder: &mut wgpu::CommandEncoder, color: &wgpu::Texture) {
        self.draw_into(device, encoder, color, &self.mask);
    }

    fn draw_into(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        color: &wgpu::Texture,
        into: &wgpu::Texture,
    ) {
        let view = |t: &wgpu::Texture| t.create_view(&wgpu::TextureViewDescriptor::default());
        let (everything, solid, mask) = (view(color), view(&self.solid), view(into));
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("fsr_mask_bind_group"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&everything),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&solid),
                },
            ],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("fsr_mask_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &mask,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
}

#[derive(Debug, Hash, PartialEq, Eq, Clone, RenderLabel)]
struct SolidCopyLabel;

/// Keeps the picture as it is before the see-through things are drawn.
#[derive(Default)]
struct SolidCopyNode;

impl ViewNode for SolidCopyNode {
    type ViewQuery = (&'static FsrUpscale, &'static ViewTarget);

    fn run(
        &self,
        _graph: &mut RenderGraphContext,
        render_context: &mut RenderContext,
        (_, target): QueryItem<Self::ViewQuery>,
        world: &World,
    ) -> Result<(), NodeRunError> {
        if world.resource::<FsrStatus>().lock().failed.is_some() && !dry_run() {
            return Ok(());
        }
        let color: &wgpu::Texture = target.main_texture();
        let mut runtime = world.resource::<Runtime>().0.lock().unwrap_or_else(|p| p.into_inner());
        if !runtime.mask.as_ref().is_some_and(|m| m.fits(color)) {
            let device = world.resource::<RenderDevice>().wgpu_device();
            let size = UVec2::new(color.width(), color.height());
            runtime.mask = Some(MaskParts::new(device, size, color.format()));
        }
        let Some(parts) = runtime.mask.as_ref() else {
            return Ok(());
        };
        render_context.command_encoder().copy_texture_to_texture(
            color.as_image_copy(),
            parts.solid.as_image_copy(),
            color.size(),
        );
        Ok(())
    }
}

fn format_id(format: TextureFormat) -> Option<u32> {
    Some(match format {
        TextureFormat::Rgba16Float => 4,
        TextureFormat::Rgba8Unorm => 10,
        TextureFormat::Rgba8UnormSrgb => 12,
        TextureFormat::Bgra8Unorm => 14,
        TextureFormat::Bgra8UnormSrgb => 15,
        TextureFormat::Rg16Float => 18,
        TextureFormat::R8Unorm => 25,
        TextureFormat::Depth32Float => 28,
        _ => return None,
    })
}

/// Describes a texture to AMD's library.
fn resource(texture: &wgpu::Texture, usage: u32, state: u32) -> Result<Resource, String> {
    let format = format_id(texture.format()).ok_or_else(|| format!("a texture format it can't take ({:?})", texture.format()))?;
    // SAFETY: only the handle is read; the texture outlives the frame.
    let raw = unsafe { texture.as_hal::<Vulkan>() }.ok_or("the renderer isn't Vulkan")?;
    // SAFETY: as above.
    let image = unsafe { raw.raw_handle() };
    Ok(Resource {
        resource: image.as_raw() as usize as *mut c_void,
        description: ResourceDescription {
            ty: RESOURCE_TEXTURE2D,
            format,
            width: texture.width(),
            height: texture.height(),
            depth: 1,
            mip_count: texture.mip_level_count(),
            flags: 0,
            usage,
        },
        state,
    })
}

/// Creates AMD's upscaler for these sizes. Returns it and its name.
fn create_context(api: Api, device: &wgpu::Device, render: UVec2, output: UVec2) -> Result<(Context, String), String> {
    // SAFETY: the handles are read while the device is alive.
    let hal = unsafe { device.as_hal::<Vulkan>() }.ok_or("the renderer isn't Vulkan")?;
    let instance = hal.shared_instance().raw_instance();
    let mut backend = CreateBackendVk {
        header: Header {
            ty: TYPE_BACKEND_VK,
            next: std::ptr::null_mut(),
        },
        device_context: VkDeviceContext {
            device: hal.raw_device().handle().as_raw() as usize as *mut c_void,
            physical_device: hal.raw_physical_device().as_raw() as usize as *mut c_void,
            device_proc_addr: instance.fp_v1_0().get_device_proc_addr as *const c_void,
        },
    };
    let mut version = CreateUpscaleVersion {
        header: Header {
            ty: TYPE_CREATE_UPSCALE_VERSION,
            next: &mut backend.header,
        },
        version: UPSCALER_VERSION,
    };
    let mut create = CreateUpscale {
        header: Header {
            ty: TYPE_CREATE_UPSCALE,
            next: &mut version.header,
        },
        flags: FLAG_DEPTH_INVERTED | FLAG_DEPTH_INFINITE | FLAG_AUTO_EXPOSURE,
        max_render_size: Dimensions {
            width: render.x,
            height: render.y,
        },
        max_upscale_size: Dimensions {
            width: output.x,
            height: output.y,
        },
        message: None,
    };
    let mut context = std::ptr::null_mut();
    // SAFETY: the structures are laid out as in AMD's headers and live through the call.
    let code = unsafe { (api.create_context)(&mut context, &mut create.header, std::ptr::null()) };
    if code != 0 || context.is_null() {
        return Err(format!("AMD's library couldn't start the upscaler: {}", return_code(code)));
    }
    let mut made = Context {
        api,
        context,
        render,
        output,
    };
    let mut query = QueryProviderVersion {
        header: Header {
            ty: TYPE_QUERY_PROVIDER_VERSION,
            next: std::ptr::null_mut(),
        },
        version_id: 0,
        version_name: std::ptr::null(),
    };
    // SAFETY: as above; the name it returns is a C string owned by the library.
    let name = unsafe {
        if (api.query)(&mut made.context, &mut query.header) == 0 && !query.version_name.is_null() {
            CStr::from_ptr(query.version_name).to_string_lossy().into_owned()
        } else {
            "FSR".to_owned()
        }
    };
    let name = if name.to_uppercase().contains("FSR") { name } else { format!("FSR {name}") };
    Ok((made, name))
}

/// Runs commands given straight to the graphics card (AMD's, or the
/// stand-in for them) at this point of the frame, after handing the textures
/// over in the states AMD's library is told they're in. `None`: not Vulkan.
///
/// They get a command buffer of their own. wgpu only writes its own commands
/// out when a command buffer is finished, while these are written at once:
/// in a shared one they would run before everything Bevy had put there
/// earlier, which includes drawing the see-through things. (That is what
/// turned the keyboard's keys into their plain blue backlight: AMD's
/// upscaler was given the picture from before the keys were drawn.)
fn hand_over<R>(
    render_context: &mut RenderContext,
    device: &wgpu::Device,
    reads: [Option<&wgpu::Texture>; 4],
    output: &wgpu::Texture,
    commands: impl FnOnce(ash::vk::CommandBuffer) -> R,
) -> Option<R> {
    let reads = reads.into_iter().flatten().map(|texture| wgpu::TextureTransition {
        texture,
        selector: None,
        state: wgpu::TextureUses::RESOURCE,
    });
    let write = wgpu::TextureTransition {
        texture: output,
        selector: None,
        state: wgpu::TextureUses::STORAGE_READ_WRITE,
    };
    render_context
        .command_encoder()
        .transition_resources(std::iter::empty(), reads.chain(std::iter::once(write)));
    let mut own = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("fsr_sdk"),
    });
    // SAFETY: only commands are recorded; wgpu ends the command buffer.
    let done = unsafe { own.as_hal_mut::<Vulkan, _, _>(|raw| raw.map(|raw| commands(raw.raw_handle()))) };
    // (Adding it closes the shared one first, so it comes after.)
    render_context.add_command_buffer(own.finish());
    done
}

/// The developer check's stand-in for AMD's upscaler: copies the small
/// picture, enlarged, to where AMD's library would write, with commands
/// given straight to the graphics card the same way.
struct StandIn {
    device: ash::Device,
    from: ash::vk::Image,
    from_size: [i32; 2],
    to: ash::vk::Image,
    to_size: [i32; 2],
}

impl StandIn {
    fn new(device: &wgpu::Device, color: &wgpu::Texture, output: &wgpu::Texture) -> Option<Self> {
        // SAFETY: only handles are read; the textures outlive the frame.
        // (One at a time: wgpu hands each out under a lock.)
        let raw_device = unsafe { device.as_hal::<Vulkan>() }?.raw_device().clone();
        let from = unsafe { color.as_hal::<Vulkan>()?.raw_handle() };
        let to = unsafe { output.as_hal::<Vulkan>()?.raw_handle() };
        Some(Self {
            device: raw_device,
            from,
            from_size: [color.width() as i32, color.height() as i32],
            to,
            to_size: [output.width() as i32, output.height() as i32],
        })
    }

    /// # Safety
    /// The small picture must be in the state wgpu reads textures in, and
    /// the output in the one for reading and writing, as `hand_over` leaves
    /// them.
    unsafe fn run(&self, commands: ash::vk::CommandBuffer) {
        use ash::vk;
        let whole = vk::ImageSubresourceRange::default()
            .aspect_mask(vk::ImageAspectFlags::COLOR)
            .level_count(1)
            .layer_count(1);
        let layout = |old, new| {
            vk::ImageMemoryBarrier::default()
                .old_layout(old)
                .new_layout(new)
                .src_access_mask(vk::AccessFlags::MEMORY_READ | vk::AccessFlags::MEMORY_WRITE)
                .dst_access_mask(vk::AccessFlags::MEMORY_READ | vk::AccessFlags::MEMORY_WRITE)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .image(self.from)
                .subresource_range(whole)
        };
        let all = vk::PipelineStageFlags::ALL_COMMANDS;
        let read = vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL;
        let source = vk::ImageLayout::TRANSFER_SRC_OPTIMAL;
        let layers = vk::ImageSubresourceLayers::default()
            .aspect_mask(vk::ImageAspectFlags::COLOR)
            .layer_count(1);
        let corner = |[x, y]: [i32; 2]| vk::Offset3D { x, y, z: 1 };
        let region = vk::ImageBlit::default()
            .src_subresource(layers)
            .src_offsets([vk::Offset3D::default(), corner(self.from_size)])
            .dst_subresource(layers)
            .dst_offsets([vk::Offset3D::default(), corner(self.to_size)]);
        let none = vk::DependencyFlags::empty();
        // SAFETY: the commands follow Vulkan's rules for the layouts named
        // in this function's contract, and put the small picture's back.
        unsafe {
            self.device
                .cmd_pipeline_barrier(commands, all, all, none, &[], &[], &[layout(read, source)]);
            self.device.cmd_blit_image(
                commands,
                self.from,
                source,
                self.to,
                vk::ImageLayout::GENERAL,
                &[region],
                vk::Filter::LINEAR,
            );
            self.device
                .cmd_pipeline_barrier(commands, all, all, none, &[], &[], &[layout(source, read)]);
        }
    }
}

impl ViewNode for FsrNode {
    type ViewQuery = (
        &'static FsrUpscale,
        &'static ViewTarget,
        &'static ViewPrepassTextures,
        Option<&'static TemporalJitter>,
    );

    fn run(
        &self,
        _graph: &mut RenderGraphContext,
        render_context: &mut RenderContext,
        (fsr, target, prepass, temporal_jitter): QueryItem<Self::ViewQuery>,
        world: &World,
    ) -> Result<(), NodeRunError> {
        let status = world.resource::<FsrStatus>();
        let dry = dry_run();
        if !dry && status.lock().failed.is_some() {
            return Ok(());
        }
        let (Some(depth), Some(motion)) = (&prepass.depth, &prepass.motion_vectors) else {
            return Ok(());
        };
        let Some(output) = world.resource::<RenderAssets<GpuImage>>().get(&fsr.output) else {
            return Ok(());
        };
        let color: &wgpu::Texture = target.main_texture();
        let depth: &wgpu::Texture = &depth.texture.texture;
        let motion: &wgpu::Texture = &motion.texture.texture;
        let output: &wgpu::Texture = &output.texture;
        let render = UVec2::new(color.width(), color.height());
        let size = UVec2::new(output.width(), output.height());

        let mut runtime = world.resource::<Runtime>().0.lock().unwrap_or_else(|p| p.into_inner());
        // (The fields are borrowed separately below.)
        let runtime = &mut *runtime;
        let device = world.resource::<RenderDevice>().wgpu_device();
        if dry {
            // The developer check: everything but AMD's library, with a
            // plain enlarging copy in its place.
            let mask = match runtime.mask.as_ref().filter(|m| m.fits(color)) {
                Some(parts) if dry_run_shows_mask() => {
                    // Onto the picture itself, from a copy of it.
                    let encoder = render_context.command_encoder();
                    let copy = device.create_texture(&wgpu::TextureDescriptor {
                        label: Some("fsr_mask_check"),
                        size: color.size(),
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: color.format(),
                        usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                    });
                    encoder.copy_texture_to_texture(color.as_image_copy(), copy.as_image_copy(), color.size());
                    parts.draw_into(device, encoder, &copy, color);
                    None
                }
                Some(parts) => {
                    parts.draw(device, render_context.command_encoder(), color);
                    Some(&parts.mask)
                }
                None => None,
            };
            // (Their handles first: wgpu can't be asked for them while it
            // is handing out the command buffer.)
            let stand_in = StandIn::new(device, color, output);
            let done = stand_in.and_then(|stand_in| {
                hand_over(render_context, device, [Some(color), Some(depth), Some(motion), mask], output, |commands| {
                    // SAFETY: both textures are in the states `hand_over` put them in.
                    unsafe { stand_in.run(commands) }
                })
            });
            if done.is_none() {
                status.fail("the renderer isn't Vulkan".to_owned());
            }
            return Ok(());
        }
        let api = match runtime.api {
            Some(api) => api,
            None => match load_api() {
                Ok(api) => *runtime.api.insert(api),
                Err(e) => {
                    status.fail(e);
                    return Ok(());
                }
            },
        };
        // A new upscaler when the sizes change (it keeps past frames).
        let mut reset = fsr.reset;
        if runtime.context.as_ref().is_none_or(|c| c.render != render || c.output != size) {
            runtime.context = None;
            match create_context(api, device, render, size) {
                Ok((context, name)) => {
                    info!("FSR SDK: {name}, {} x {} to {} x {}", render.x, render.y, size.x, size.y);
                    status.lock().version = Some(name);
                    runtime.context = Some(context);
                    reset = true;
                }
                Err(e) => {
                    status.fail(e);
                    return Ok(());
                }
            }
        }
        let Some(context) = runtime.context.as_mut() else {
            return Ok(());
        };

        // The mask of see-through things, when its copy was made this frame.
        let mask: Option<&wgpu::Texture> = match runtime.mask.as_ref().filter(|m| m.fits(color)) {
            Some(parts) => {
                parts.draw(device, render_context.command_encoder(), color);
                Some(&parts.mask)
            }
            None => None,
        };
        let resources = (|| -> Result<[Resource; 5], String> {
            Ok([
                resource(color, USAGE_READ_ONLY, STATE_COMPUTE_READ)?,
                resource(depth, USAGE_DEPTHTARGET, STATE_COMPUTE_READ)?,
                resource(motion, USAGE_READ_ONLY, STATE_COMPUTE_READ)?,
                resource(output, USAGE_UAV, STATE_UNORDERED_ACCESS)?,
                match mask {
                    Some(mask) => resource(mask, USAGE_READ_ONLY, STATE_COMPUTE_READ)?,
                    None => Resource::NONE,
                },
            ])
        })();
        let [color_r, depth_r, motion_r, output_r, mask_r] = match resources {
            Ok(r) => r,
            Err(e) => {
                status.fail(e);
                return Ok(());
            }
        };
        // Bevy shifts the view the other way round from how AMD counts it.
        let offset = temporal_jitter.map_or(Vec2::ZERO, |j| -j.offset);
        let mut dispatch = DispatchUpscale {
            header: Header {
                ty: TYPE_DISPATCH_UPSCALE,
                next: std::ptr::null_mut(),
            },
            command_list: std::ptr::null_mut(),
            color: color_r,
            depth: depth_r,
            motion_vectors: motion_r,
            exposure: Resource::NONE,
            // Both: trust the new frame there, and let go of what was kept.
            reactive: mask_r,
            transparency_and_composition: mask_r,
            output: output_r,
            jitter_offset: Coords { x: offset.x, y: offset.y },
            // Bevy's motion vectors: where a pixel came from, the other way
            // round, as a fraction of the picture.
            motion_vector_scale: Coords {
                x: -(render.x as f32),
                y: -(render.y as f32),
            },
            render_size: Dimensions {
                width: render.x,
                height: render.y,
            },
            upscale_size: Dimensions {
                width: size.x,
                height: size.y,
            },
            enable_sharpening: fsr.sharpness > 0.0,
            sharpness: fsr.sharpness.clamp(0.0, 1.0),
            frame_time_delta: fsr.frame_ms.clamp(1.0, 1000.0),
            pre_exposure: 1.0,
            reset,
            camera_near: fsr.camera_near,
            camera_far: f32::MAX,
            camera_fov_angle_vertical: fsr.camera_fov,
            view_space_to_meters_factor: 1.0,
            flags: 0,
        };

        let code = hand_over(render_context, device, [Some(color), Some(depth), Some(motion), mask], output, |commands| {
            dispatch.command_list = commands.as_raw() as usize as *mut c_void;
            // SAFETY: AMD's library records its commands into a command
            // buffer of this frame; the structures match its headers.
            unsafe { (api.dispatch)(&mut context.context, &dispatch.header) }
        })
        .unwrap_or(u32::MAX);
        if code != 0 {
            runtime.context = None;
            status.fail(if code == u32::MAX {
                "the renderer isn't Vulkan".to_owned()
            } else {
                format!("AMD's library couldn't upscale: {}", return_code(code))
            });
            return Ok(());
        }
        status.lock().frames += 1;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{offset_of, size_of};

    /// The structures must match AMD's C headers byte for byte.
    #[test]
    fn layouts_match_the_headers() {
        assert_eq!(size_of::<Header>(), 16);
        assert_eq!(size_of::<ResourceDescription>(), 32);
        assert_eq!(size_of::<Resource>(), 48);
        assert_eq!(offset_of!(Resource, state), 40);
        assert_eq!(size_of::<CreateBackendVk>(), 40);
        assert_eq!(offset_of!(CreateUpscale, max_upscale_size), 28);
        assert_eq!(offset_of!(CreateUpscale, message), 40);
        assert_eq!(size_of::<CreateUpscale>(), 48);
        assert_eq!(size_of::<CreateUpscaleVersion>(), 24);
        assert_eq!(offset_of!(DispatchUpscale, color), 24);
        assert_eq!(offset_of!(DispatchUpscale, output), 24 + 6 * 48);
        assert_eq!(offset_of!(DispatchUpscale, jitter_offset), 360);
        assert_eq!(offset_of!(DispatchUpscale, upscale_size), 384);
        assert_eq!(offset_of!(DispatchUpscale, enable_sharpening), 392);
        assert_eq!(offset_of!(DispatchUpscale, sharpness), 396);
        assert_eq!(offset_of!(DispatchUpscale, reset), 408);
        assert_eq!(offset_of!(DispatchUpscale, camera_near), 412);
        assert_eq!(offset_of!(DispatchUpscale, flags), 428);
        assert_eq!(size_of::<DispatchUpscale>(), 432);
        assert_eq!(offset_of!(QueryProviderVersion, version_name), 24);
    }

    #[test]
    fn the_mask_shader_is_valid() {
        let module = naga::front::wgsl::parse_str(&mask_shader()).expect("parses");
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::empty())
            .validate(&module)
            .expect("validates");
    }

    #[test]
    fn jitter_stays_within_half_a_pixel_and_repeats() {
        // Half size: 8 * 2 * 2 = 32 steps.
        let all: Vec<Vec2> = (0..32).map(|f| jitter(f, 640, 1280)).collect();
        assert!(all.iter().all(|j| j.x.abs() <= 0.5 && j.y.abs() <= 0.5));
        assert_eq!(jitter(32, 640, 1280), all[0]);
        assert_ne!(all[0], all[1]);
        // Spread out, not bunched up.
        let mean = all.iter().copied().sum::<Vec2>() / 32.0;
        assert!(mean.length() < 0.06, "{mean}");
    }

    #[test]
    fn says_when_the_files_are_missing() {
        // (On Linux: that it's Windows-only.)
        if !dlls_present() {
            assert!(load_api().is_err());
        }
    }
}
