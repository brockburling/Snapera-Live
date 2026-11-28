//! Transparency for the upscalers that don't keep it (AMD's FSR SDK and
//! NVIDIA DLSS write a picture with no see-through part).
//!
//! The avatar is drawn small over nothing, so the small picture knows where
//! the avatar is: its alpha. This module brings that alpha up to the
//! output's size itself, next to the upscaler doing the colors:
//!
//! - each frame the small picture is drawn a little shifted (the upscalers
//!   build detail from that), so its edge falls on other pixels each time;
//! - the shift is undone, and the frames are blended over time, each small
//!   pixel counting for the output pixels its middle falls near: that turns
//!   the small picture's hard, stair-stepped edge into the edge as it would
//!   be drawn at the output's size, which is where the upscaler puts the
//!   colors' edge too (a mismatch shows as a thin dark or background-colored
//!   line along the avatar);
//! - what was blended before is taken from where each spot was a frame ago
//!   (the camera keeps how things moved, for the upscaler), and held to what
//!   the small picture shows around that spot now, so the edge neither lags
//!   behind a moving avatar nor trails after it.
//!
//! The result lands in an image (one channel, output size) that the copy
//! step reads as the output's alpha.

use std::sync::Mutex;

use bevy::camera::MainPassResolutionOverride;
use bevy::core_pipeline::core_3d::graph::{Core3d, Node3d};
use bevy::core_pipeline::prepass::ViewPrepassTextures;
use bevy::ecs::query::QueryItem;
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::camera::TemporalJitter;
use bevy::render::extract_component::{ExtractComponent, ExtractComponentPlugin};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_graph::{NodeRunError, RenderGraphContext, RenderGraphExt, RenderLabel, ViewNode, ViewNodeRunner};
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureUsages};
use bevy::render::renderer::{RenderContext, RenderDevice, RenderQueue};
use bevy::render::texture::GpuImage;
use bevy::render::view::ViewTarget;

/// On the avatar's camera: keep its alpha, brought up to the output's size,
/// in this image.
#[derive(Component, Clone, ExtractComponent)]
pub struct KeepAlpha {
    pub into: Handle<Image>,
}

/// An image for the alpha: one channel, the output's size.
pub fn alpha_image(width: u32, height: u32) -> Image {
    let mut image = Image::new_fill(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[255],
        FORMAT,
        default(),
    );
    image.texture_descriptor.usage = TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST;
    image
}

const FORMAT: TextureFormat = TextureFormat::R8Unorm;

/// How much of a frame goes into the blend at most (for a sample right on
/// the output pixel; less the farther off it is). Little, so the edge holds
/// still: the shift repeats after eight to thirty-two frames.
const BLEND: f32 = 0.25;

/// Developer check: `SNAPERA_ALPHA_SHIFT=-1` undoes the shift the wrong way,
/// `=0` not at all. (Measured against a full-size render on a still scene,
/// the right way comes closest.)
fn shift_sign() -> f32 {
    use std::sync::OnceLock;
    static SIGN: OnceLock<f32> = OnceLock::new();
    *SIGN.get_or_init(|| {
        std::env::var("SNAPERA_ALPHA_SHIFT")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1.0)
    })
}

const SHADER: &str = r"
struct Params {
    // The small picture's size in pixels, and this frame's shift in them.
    region: vec2<f32>,
    shift: vec2<f32>,
    // The output's size, how much of a frame to blend in at most, and
    // whether there's anything blended before (0: start from this frame).
    out_size: vec2<f32>,
    blend: f32,
    has_before: f32,
    // Whether `motion` holds how things moved since the last frame.
    has_motion: f32,
    pad0: f32,
    pad1: f32,
    pad2: f32,
}

@group(0) @binding(0) var small: texture_2d<f32>;
@group(0) @binding(1) var before: texture_2d<f32>;
@group(0) @binding(2) var<uniform> params: Params;
@group(0) @binding(3) var motion: texture_2d<f32>;
@group(0) @binding(4) var smooth_sampler: sampler;

@vertex
fn vertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    // One triangle over the whole picture.
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
}

fn inside(p: vec2<i32>) -> vec2<i32> {
    return clamp(p, vec2<i32>(0), vec2<i32>(params.region) - vec2<i32>(1));
}

fn alpha_at(p: vec2<i32>) -> f32 {
    return textureLoad(small, inside(p), 0).a;
}

@fragment
fn fragment(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let uv = at.xy / params.out_size;
    // Where this output pixel is in the small picture, the shift undone.
    let spot = uv * params.region + params.shift;

    // This frame alone, smoothly: what there is to go by when nothing was
    // blended before, or what was has gone out of the picture.
    let low = spot - vec2<f32>(0.5);
    let corner = vec2<i32>(floor(low));
    let part = low - floor(low);
    let now = mix(
        mix(alpha_at(corner), alpha_at(corner + vec2<i32>(1, 0)), part.x),
        mix(alpha_at(corner + vec2<i32>(0, 1)), alpha_at(corner + vec2<i32>(1, 1)), part.x),
        part.y,
    );

    // The small picture's pixel this output pixel falls in, and how far its
    // middle is from the output pixel's, in output pixels: a sample close
    // by says a lot about this pixel, one far off little. Over the frames,
    // each shifted differently, the close ones add up to the edge as it
    // would be drawn at the output's size.
    let near = vec2<i32>(floor(spot));
    let off = (vec2<f32>(near) + vec2<f32>(0.5) - spot) * params.out_size / params.region;
    let weight = exp(-dot(off, off) / 0.5);
    let sample = alpha_at(near);

    // Around here: the least and most alpha (the blend is held between
    // them, so nothing trails), and the fastest movement (an edge moves
    // with the thing it's the edge of).
    var lowest = sample;
    var highest = sample;
    var moved = vec2<f32>(0.0);
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let p = near + vec2<i32>(x, y);
            let v = alpha_at(p);
            lowest = min(lowest, v);
            highest = max(highest, v);
            if params.has_motion > 0.5 {
                let m = textureLoad(motion, inside(p), 0).xy;
                if dot(m, m) > dot(moved, moved) {
                    moved = m;
                }
            }
        }
    }

    // What was blended before, from where this spot was a frame ago.
    let origin = uv - moved;
    let was_there = textureSampleLevel(before, smooth_sampler, origin, 0.0).r;
    let in_picture = all(origin >= vec2<f32>(0.0)) && all(origin <= vec2<f32>(1.0));
    let was = clamp(select(now, was_there, in_picture), lowest, highest);
    let result = mix(was, sample, clamp(params.blend * weight, 0.0, 1.0));
    return vec4<f32>(select(now, result, params.has_before > 0.5), 0.0, 0.0, 1.0);
}
";

/// The two pictures the blend goes back and forth between, and what draws
/// it. Made again when the output's size changes.
struct Parts {
    size: UVec2,
    /// `turn` says which one was written last.
    pictures: [wgpu::Texture; 2],
    turn: usize,
    /// Nothing has been blended yet.
    fresh: bool,
    params: wgpu::Buffer,
    sampler: wgpu::Sampler,
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
}

impl Parts {
    fn new(device: &wgpu::Device, size: UVec2) -> Self {
        let picture = |label| {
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
                format: FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            })
        };
        let texture = |binding, filterable| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("alpha_layout"),
            entries: &[
                texture(0, false),
                texture(1, true),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                texture(3, false),
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("alpha_shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("alpha_pipeline_layout"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("alpha_pipeline"),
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
                targets: &[Some(FORMAT.into())],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview: None,
            cache: None,
        });
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("alpha_params"),
            size: PARAMS_BYTES as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("alpha_sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self {
            size,
            pictures: [picture("alpha_blend_a"), picture("alpha_blend_b")],
            turn: 0,
            fresh: true,
            params,
            sampler,
            layout,
            pipeline,
        }
    }
}

const PARAMS_BYTES: usize = 48;

/// The shader's numbers, as it reads them.
fn params_bytes(
    region: Vec2,
    shift: Vec2,
    out_size: Vec2,
    blend: f32,
    has_before: bool,
    has_motion: bool,
) -> [u8; PARAMS_BYTES] {
    let flag = |on: bool| if on { 1.0 } else { 0.0 };
    let values = [
        region.x,
        region.y,
        shift.x,
        shift.y,
        out_size.x,
        out_size.y,
        blend,
        flag(has_before),
        flag(has_motion),
    ];
    let mut bytes = [0u8; PARAMS_BYTES];
    for (slot, value) in bytes.chunks_exact_mut(4).zip(values) {
        slot.copy_from_slice(&value.to_le_bytes());
    }
    bytes
}

#[derive(Resource, Default)]
struct Runtime(Mutex<Option<Parts>>);

#[derive(Debug, Hash, PartialEq, Eq, Clone, RenderLabel)]
struct AlphaLabel;

/// Runs once everything is drawn and before the upscaler takes the picture.
#[derive(Default)]
struct AlphaNode;

impl ViewNode for AlphaNode {
    type ViewQuery = (
        &'static KeepAlpha,
        &'static ViewTarget,
        Option<&'static TemporalJitter>,
        Option<&'static MainPassResolutionOverride>,
        Option<&'static ViewPrepassTextures>,
    );

    fn run(
        &self,
        _graph: &mut RenderGraphContext,
        render_context: &mut RenderContext,
        (keep, target, jitter, small_size, prepass): QueryItem<Self::ViewQuery>,
        world: &World,
    ) -> Result<(), NodeRunError> {
        let Some(into) = world.resource::<RenderAssets<GpuImage>>().get(&keep.into) else {
            return Ok(());
        };
        let into: &wgpu::Texture = &into.texture;
        if into.format() != FORMAT {
            return Ok(());
        }
        let color: &wgpu::Texture = target.main_texture();
        let size = UVec2::new(into.width(), into.height());
        // (DLSS draws small into a corner of a full-size picture.)
        let whole = UVec2::new(color.width(), color.height());
        let region = small_size.map_or(whole, |s| s.0.min(whole));
        let device = world.resource::<RenderDevice>().wgpu_device();
        let mut runtime = world.resource::<Runtime>().0.lock().unwrap_or_else(|p| p.into_inner());
        if !runtime.as_ref().is_some_and(|p| p.size == size) {
            *runtime = Some(Parts::new(device, size));
        }
        let Some(parts) = runtime.as_mut() else {
            return Ok(());
        };
        // The picture is drawn shifted against the offset (see Bevy's
        // `TemporalJitter::jitter_projection`): what belongs at a spot is
        // found the offset back from it.
        // How things moved since the last frame, where the camera keeps it
        // (laid out like the picture itself).
        let motion: Option<&wgpu::Texture> = prepass
            .and_then(|p| p.motion_vectors.as_ref())
            .map(|m| &*m.texture.texture)
            .filter(|m| m.sample_count() == 1 && (m.width(), m.height()) == (color.width(), color.height()));
        let shift = -jitter.map_or(Vec2::ZERO, |j| j.offset) * shift_sign();
        world.resource::<RenderQueue>().write_buffer(
            &parts.params,
            0,
            &params_bytes(region.as_vec2(), shift, size.as_vec2(), BLEND, !parts.fresh, motion.is_some()),
        );
        let (before, after) = (&parts.pictures[parts.turn], &parts.pictures[1 - parts.turn]);
        let view = |t: &wgpu::Texture| t.create_view(&wgpu::TextureViewDescriptor::default());
        let (small, before_view, after_view) = (view(color), view(before), view(after));
        // (With no movement kept, any picture stands in: it isn't read.)
        let motion_view = view(motion.unwrap_or(before));
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("alpha_bind_group"),
            layout: &parts.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&small),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&before_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: parts.params.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&motion_view),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Sampler(&parts.sampler),
                },
            ],
        });
        let encoder = render_context.command_encoder();
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("alpha_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &after_view,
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
            pass.set_pipeline(&parts.pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        encoder.copy_texture_to_texture(after.as_image_copy(), into.as_image_copy(), after.size());
        parts.turn = 1 - parts.turn;
        parts.fresh = false;
        Ok(())
    }
}

pub struct AlphaPlugin;

impl Plugin for AlphaPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(ExtractComponentPlugin::<KeepAlpha>::default());
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .init_resource::<Runtime>()
            .add_render_graph_node::<ViewNodeRunner<AlphaNode>>(Core3d, AlphaLabel)
            .add_render_graph_edges(Core3d, (Node3d::MainTransparentPass, AlphaLabel, Node3d::EndMainPass));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shader_is_valid() {
        let module = naga::front::wgsl::parse_str(SHADER).expect("the alpha shader parses");
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::empty())
            .validate(&module)
            .expect("the alpha shader is valid");
    }

    #[test]
    fn hands_the_shader_its_numbers() {
        let size = (Vec2::new(1280.0, 720.0), Vec2::new(1920.0, 1080.0));
        let bytes = params_bytes(size.0, Vec2::new(0.25, -0.5), size.1, 0.2, true, false);
        let read = |i: usize| f32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap());
        assert_eq!((read(0), read(1), read(2), read(3)), (1280.0, 720.0, 0.25, -0.5));
        assert_eq!((read(4), read(5), read(6), read(7)), (1920.0, 1080.0, 0.2, 1.0));
        assert_eq!((read(8), read(9)), (0.0, 0.0));
        let fresh = params_bytes(Vec2::ONE, Vec2::ZERO, Vec2::ONE, 0.2, false, true);
        assert_eq!((fresh[28..32].to_vec(), fresh[32..36].to_vec()), (0.0f32.to_le_bytes().to_vec(), 1.0f32.to_le_bytes().to_vec()));
        // (The shader's block of numbers is this long, padding included.)
        assert_eq!(bytes.len(), 48);
    }

    #[test]
    fn the_alpha_image_starts_solid() {
        let image = alpha_image(4, 2);
        assert_eq!(image.texture_descriptor.format, TextureFormat::R8Unorm);
        assert_eq!(image.data.as_deref(), Some(&[255u8; 8][..]));
    }
}
