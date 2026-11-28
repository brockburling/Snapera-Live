//! Spout without the copy: the output goes from Snapera's picture on the
//! graphics card straight into the texture Spout shares, without coming off
//! the card and going back on.
//!
//! Spout's shared texture belongs to DirectX 11 (see `spout`). With the
//! Vulkan renderer, that same texture is opened from Vulkan's side
//! (`VK_KHR_external_memory_win32`, by the texture's shared handle), and
//! each frame one copy on the graphics card fills it from the output.
//! Nothing is read back to the processor.
//!
//! It needs the Vulkan renderer (which Snapera uses with DLSS and with AMD's
//! FSR SDK) and a graphics driver that can open DirectX textures. Where it
//! can't be set up, or if Snapera died while trying it the time before,
//! `spout` goes on copying frames the plain way.

use std::sync::{Arc, Mutex};

use ash::vk;
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::graph::CameraDriverLabel;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_graph::{Node, NodeRunError, RenderGraph, RenderGraphContext, RenderLabel};
use bevy::render::renderer::RenderContext;
use bevy::render::texture::GpuImage;
use wgpu::hal::api::Vulkan;

/// Developer check (`SNAPERA_SPOUT_DRY_RUN=1`): the whole path, on any
/// system, with a plain texture standing in for Spout's shared one.
pub fn dry_run() -> bool {
    use std::sync::OnceLock;
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("SNAPERA_SPOUT_DRY_RUN").is_some())
}

/// Where sharing without the copy stands.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum DirectState {
    #[default]
    Idle,
    Sending {
        width: u32,
        height: u32,
    },
    /// It can't be done here (why); frames are copied the plain way.
    Failed(String),
}

#[derive(Clone, Default)]
pub struct DirectShared(Arc<Mutex<DirectState>>);

impl DirectShared {
    pub fn state(&self) -> DirectState {
        self.0.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    pub fn set(&self, state: DirectState) {
        let mut now = self.0.lock().unwrap_or_else(|p| p.into_inner());
        if *now != state {
            *now = state;
        }
    }
}

/// What the renderer is asked to do, set by `spout` each frame.
#[derive(Resource, Clone, ExtractResource)]
pub struct DirectLink {
    /// Fill Spout's texture from the output, on the graphics card.
    pub on: bool,
    pub output: Handle<Image>,
    pub shared: DirectShared,
}

/// Remembers that sharing without the copy is being set up, so that dying
/// in the middle of it (a graphics driver that can't) is noticed at the
/// next start, which then copies the plain way.
pub mod guard {
    use std::path::PathBuf;

    fn marker() -> PathBuf {
        snapera_shared::paths::settings_file(snapera_shared::paths::App::Live).with_file_name("spout-direct-starting")
    }

    /// Whether the last start died setting it up. Read once, at the first
    /// ask: this session then copies the plain way, and the marker goes
    /// once it has run [`TRY_AGAIN_AFTER`] seconds, so the next start tries
    /// again (one bad start no longer means copying for good).
    pub fn failed_last_time() -> bool {
        static FAILED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *FAILED.get_or_init(|| marker().exists())
    }

    pub const TRY_AGAIN_AFTER: f64 = 60.0;

    /// Clears the marker of an earlier failure (see [`failed_last_time`]).
    pub fn forgive() {
        if marker().exists() {
            let _ = std::fs::remove_file(marker());
            bevy::log::info!("Spout: the next start tries sharing without the copy again");
        }
    }

    pub fn starting() {
        let path = marker();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, "Snapera Live was setting up Spout without the copy.\n");
    }

    pub fn passed() {
        let _ = std::fs::remove_file(marker());
    }
}

/// The texture Vulkan fills: Spout's shared one, opened from this side.
struct Target {
    image: vk::Image,
    memory: vk::DeviceMemory,
    size: (u32, u32),
}

#[derive(Default)]
struct Runtime {
    device: Option<ash::Device>,
    target: Option<Target>,
    /// Ones no longer used, kept until the frames that may still write to
    /// them are done (frames left).
    retired: Vec<(Target, u32)>,
    frames: u64,
}

impl Runtime {
    fn retire(&mut self) {
        if let Some(target) = self.target.take() {
            self.retired.push((target, 4));
        }
    }

    fn age(&mut self) {
        let Some(device) = self.device.as_ref() else {
            return;
        };
        for (_, left) in &mut self.retired {
            *left = left.saturating_sub(1);
        }
        self.retired.retain(|(target, left)| {
            if *left > 0 {
                return true;
            }
            // SAFETY: made by this device, and no frame uses it any more.
            unsafe {
                device.destroy_image(target.image, None);
                device.free_memory(target.memory, None);
            }
            false
        });
    }
}

#[derive(Resource, Default)]
struct DirectRuntime(Mutex<Runtime>);

const FORMAT: vk::Format = vk::Format::B8G8R8A8_UNORM;

fn image_info(width: u32, height: u32) -> vk::ImageCreateInfo<'static> {
    vk::ImageCreateInfo::default()
        .image_type(vk::ImageType::TYPE_2D)
        .format(FORMAT)
        .extent(vk::Extent3D {
            width,
            height,
            depth: 1,
        })
        .mip_levels(1)
        .array_layers(1)
        .samples(vk::SampleCountFlags::TYPE_1)
        .tiling(vk::ImageTiling::OPTIMAL)
        // (What a DirectX texture made to be drawn to and read stands for.)
        .usage(
            vk::ImageUsageFlags::TRANSFER_DST
                | vk::ImageUsageFlags::TRANSFER_SRC
                | vk::ImageUsageFlags::SAMPLED
                | vk::ImageUsageFlags::COLOR_ATTACHMENT,
        )
        .sharing_mode(vk::SharingMode::EXCLUSIVE)
        .initial_layout(vk::ImageLayout::UNDEFINED)
}

/// The first memory type both allow.
fn memory_type(allowed: u32, also: u32) -> Option<u32> {
    let both = allowed & also;
    (both != 0).then(|| both.trailing_zeros())
}

/// The developer check's stand-in: a texture of Vulkan's own.
fn plain_target(
    instance: &ash::Instance,
    physical: vk::PhysicalDevice,
    device: &ash::Device,
    (width, height): (u32, u32),
) -> Result<Target, String> {
    // SAFETY: plain Vulkan calls on the renderer's own device; what's made
    // is destroyed on every way out that doesn't hand it over.
    unsafe {
        let image = device
            .create_image(&image_info(width, height), None)
            .map_err(|e| format!("couldn't make a texture ({e})"))?;
        let needs = device.get_image_memory_requirements(image);
        let kinds = instance.get_physical_device_memory_properties(physical);
        let on_card = (0..kinds.memory_type_count)
            .filter(|i| {
                kinds.memory_types[*i as usize]
                    .property_flags
                    .contains(vk::MemoryPropertyFlags::DEVICE_LOCAL)
            })
            .fold(0u32, |bits, i| bits | (1 << i));
        let made = memory_type(needs.memory_type_bits, on_card)
            .ok_or_else(|| "no memory for it".to_owned())
            .and_then(|index| {
                let info = vk::MemoryAllocateInfo::default()
                    .allocation_size(needs.size)
                    .memory_type_index(index);
                device.allocate_memory(&info, None).map_err(|e| format!("no memory for it ({e})"))
            })
            .and_then(|memory| {
                device.bind_image_memory(image, memory, 0).map(|()| memory).map_err(|e| {
                    device.free_memory(memory, None);
                    format!("couldn't back the texture ({e})")
                })
            });
        match made {
            Ok(memory) => Ok(Target {
                image,
                memory,
                size: (width, height),
            }),
            Err(why) => {
                device.destroy_image(image, None);
                Err(why)
            }
        }
    }
}

/// Spout's shared DirectX 11 texture, opened from Vulkan by its handle.
#[cfg(windows)]
fn shared_target(
    instance: &ash::Instance,
    physical: vk::PhysicalDevice,
    device: &ash::Device,
    (width, height): (u32, u32),
) -> Result<Target, String> {
    const KIND: vk::ExternalMemoryHandleTypeFlags = vk::ExternalMemoryHandleTypeFlags::D3D11_TEXTURE_KMT;
    let handle = crate::spout::direct_target(width, height)? as usize;
    // SAFETY: plain Vulkan calls on the renderer's own device, with a handle
    // DirectX just gave for a texture of this size and kind; what's made is
    // destroyed on every way out that doesn't hand it over.
    unsafe {
        // Can this driver open such a texture at all?
        let plain = image_info(width, height);
        let mut from_outside = vk::PhysicalDeviceExternalImageFormatInfo::default().handle_type(KIND);
        let asked = vk::PhysicalDeviceImageFormatInfo2::default()
            .format(plain.format)
            .ty(plain.image_type)
            .tiling(plain.tiling)
            .usage(plain.usage)
            .push_next(&mut from_outside);
        let mut outside = vk::ExternalImageFormatProperties::default();
        let mut answer = vk::ImageFormatProperties2::default().push_next(&mut outside);
        instance
            .get_physical_device_image_format_properties2(physical, &asked, &mut answer)
            .map_err(|e| format!("the graphics driver can't open DirectX textures from Vulkan ({e})"))?;
        if !outside
            .external_memory_properties
            .external_memory_features
            .contains(vk::ExternalMemoryFeatureFlags::IMPORTABLE)
        {
            return Err("the graphics driver can't open DirectX textures from Vulkan".into());
        }

        let mut shared = vk::ExternalMemoryImageCreateInfo::default().handle_types(KIND);
        let info = image_info(width, height).push_next(&mut shared);
        let image = device
            .create_image(&info, None)
            .map_err(|e| format!("couldn't open the shared texture ({e})"))?;
        let needs = device.get_image_memory_requirements(image);
        let win32 = ash::khr::external_memory_win32::Device::new(instance, device);
        let mut of_handle = vk::MemoryWin32HandlePropertiesKHR::default();
        let made = win32
            .get_memory_win32_handle_properties(KIND, handle as _, &mut of_handle)
            .map_err(|e| format!("the shared texture's handle wasn't taken ({e})"))
            .and_then(|()| {
                memory_type(needs.memory_type_bits, of_handle.memory_type_bits)
                    .ok_or_else(|| "no memory type fits the shared texture".to_owned())
            })
            .and_then(|index| {
                let mut import = vk::ImportMemoryWin32HandleInfoKHR::default()
                    .handle_type(KIND)
                    .handle(handle as _);
                // (A DirectX texture's memory is that texture's alone.)
                let mut whole = vk::MemoryDedicatedAllocateInfo::default().image(image);
                let info = vk::MemoryAllocateInfo::default()
                    .allocation_size(needs.size)
                    .memory_type_index(index)
                    .push_next(&mut import)
                    .push_next(&mut whole);
                device
                    .allocate_memory(&info, None)
                    .map_err(|e| format!("couldn't take over the shared texture's memory ({e})"))
            })
            .and_then(|memory| {
                device.bind_image_memory(image, memory, 0).map(|()| memory).map_err(|e| {
                    device.free_memory(memory, None);
                    format!("couldn't back the shared texture ({e})")
                })
            });
        match made {
            Ok(memory) => Ok(Target {
                image,
                memory,
                size: (width, height),
            }),
            Err(why) => {
                device.destroy_image(image, None);
                Err(why)
            }
        }
    }
}

#[cfg(not(windows))]
fn shared_target(
    _instance: &ash::Instance,
    _physical: vk::PhysicalDevice,
    _device: &ash::Device,
    _size: (u32, u32),
) -> Result<Target, String> {
    Err("Spout needs Windows".into())
}

/// Copies the whole output into the target, with commands given straight to
/// the graphics card.
///
/// # Safety
/// `from` must be in the state wgpu copies textures from, both must be
/// `size` big, and `commands` must be a command buffer being recorded.
unsafe fn record_copy(device: &ash::Device, commands: vk::CommandBuffer, from: vk::Image, to: vk::Image, size: (u32, u32)) {
    let whole = vk::ImageSubresourceRange::default()
        .aspect_mask(vk::ImageAspectFlags::COLOR)
        .level_count(1)
        .layer_count(1);
    // (All of it is written over, so what it held needn't be kept.)
    let ready = vk::ImageMemoryBarrier::default()
        .old_layout(vk::ImageLayout::UNDEFINED)
        .new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
        .src_access_mask(vk::AccessFlags::empty())
        .dst_access_mask(vk::AccessFlags::TRANSFER_WRITE)
        .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .image(to)
        .subresource_range(whole);
    let layers = vk::ImageSubresourceLayers::default()
        .aspect_mask(vk::ImageAspectFlags::COLOR)
        .layer_count(1);
    let region = vk::ImageCopy::default()
        .src_subresource(layers)
        .dst_subresource(layers)
        .extent(vk::Extent3D {
            width: size.0,
            height: size.1,
            depth: 1,
        });
    // SAFETY: as this function's own contract says.
    unsafe {
        device.cmd_pipeline_barrier(
            commands,
            vk::PipelineStageFlags::TOP_OF_PIPE,
            vk::PipelineStageFlags::TRANSFER,
            vk::DependencyFlags::empty(),
            &[],
            &[],
            &[ready],
        );
        device.cmd_copy_image(
            commands,
            from,
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            to,
            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            &[region],
        );
    }
}

#[derive(Debug, Hash, PartialEq, Eq, Clone, RenderLabel)]
struct DirectLabel;

/// Runs once every camera has drawn: the output is finished.
struct DirectNode;

impl Node for DirectNode {
    fn run<'w>(
        &self,
        _graph: &mut RenderGraphContext,
        render_context: &mut RenderContext<'w>,
        world: &'w World,
    ) -> Result<(), NodeRunError> {
        let (Some(link), Some(runtime)) = (world.get_resource::<DirectLink>(), world.get_resource::<DirectRuntime>())
        else {
            return Ok(());
        };
        let mut runtime = runtime.0.lock().unwrap_or_else(|p| p.into_inner());
        runtime.age();
        if !link.on || matches!(link.shared.state(), DirectState::Failed(_)) {
            runtime.retire();
            return Ok(());
        }
        let Some(output) = world.resource::<RenderAssets<GpuImage>>().get(&link.output) else {
            return Ok(());
        };
        let output: &wgpu::Texture = &output.texture;
        let size = (output.width(), output.height());
        let wgpu_device = render_context.render_device().wgpu_device().clone();

        if !runtime.target.as_ref().is_some_and(|t| t.size == size) {
            runtime.retire();
            // SAFETY: only handles are read, and cloned before the lock on
            // the device is let go.
            let parts = unsafe { wgpu_device.as_hal::<Vulkan>() }.map(|hal| {
                (
                    hal.shared_instance().raw_instance().clone(),
                    hal.raw_physical_device(),
                    hal.raw_device().clone(),
                )
            });
            let Some((instance, physical, device)) = parts else {
                link.shared.set(DirectState::Failed("it needs the Vulkan renderer".into()));
                return Ok(());
            };
            let made = if dry_run() {
                plain_target(&instance, physical, &device, size)
            } else {
                // (If this kills Snapera, the next start knows.)
                guard::starting();
                runtime.frames = 0;
                shared_target(&instance, physical, &device, size)
            };
            match made {
                Ok(target) => {
                    info!("Spout: sharing {} × {} without copying frames off the graphics card", size.0, size.1);
                    runtime.device = Some(device);
                    runtime.target = Some(target);
                }
                Err(why) => {
                    warn!("Spout without the copy: {why}; copying frames the plain way");
                    guard::passed();
                    link.shared.set(DirectState::Failed(why));
                    return Ok(());
                }
            }
        }
        let (Some(device), Some(target)) = (runtime.device.clone(), runtime.target.as_ref()) else {
            return Ok(());
        };
        let to = target.image;
        // SAFETY: only the handle is read; the texture outlives the frame.
        let Some(from) = (unsafe { output.as_hal::<Vulkan>() }).map(|raw| unsafe { raw.raw_handle() }) else {
            link.shared.set(DirectState::Failed("it needs the Vulkan renderer".into()));
            return Ok(());
        };
        // The output in the state copies are made from; then commands of our
        // own, in a command buffer of their own so they come after
        // everything drawn so far (see `fsr_sdk::hand_over`).
        render_context.command_encoder().transition_resources(
            std::iter::empty(),
            std::iter::once(wgpu::TextureTransition {
                texture: output,
                selector: None,
                state: wgpu::TextureUses::COPY_SRC,
            }),
        );
        let mut own = wgpu_device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("spout_direct"),
        });
        // SAFETY: only commands are recorded (wgpu ends the command buffer);
        // the output was just put in the copy-from state, and both textures
        // are `size` big.
        let recorded = unsafe {
            own.as_hal_mut::<Vulkan, _, _>(|raw| {
                raw.map(|raw| record_copy(&device, raw.raw_handle(), from, to, size)).is_some()
            })
        };
        render_context.add_command_buffer(own.finish());
        if !recorded {
            link.shared.set(DirectState::Failed("it needs the Vulkan renderer".into()));
            return Ok(());
        }
        if !dry_run() {
            crate::spout::direct_sent();
        }
        runtime.frames += 1;
        // It has run for a while: it works on this PC.
        if runtime.frames == 120 {
            guard::passed();
        }
        link.shared.set(DirectState::Sending {
            width: size.0,
            height: size.1,
        });
        Ok(())
    }
}

pub struct SpoutDirectPlugin;

impl Plugin for SpoutDirectPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(ExtractResourcePlugin::<DirectLink>::default());
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app.init_resource::<DirectRuntime>();
        let mut graph = render_app.world_mut().resource_mut::<RenderGraph>();
        graph.add_node(DirectLabel, DirectNode);
        graph.add_node_edge(CameraDriverLabel, DirectLabel);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_a_memory_type_both_allow() {
        assert_eq!(memory_type(0b1010, 0b0110), Some(1));
        assert_eq!(memory_type(0b1000, 0b1000), Some(3));
        assert_eq!(memory_type(0b0101, 0b1010), None);
    }

    #[test]
    fn says_where_it_stands() {
        let shared = DirectShared::default();
        assert_eq!(shared.state(), DirectState::Idle);
        shared.set(DirectState::Sending { width: 4, height: 2 });
        let other = shared.clone();
        other.set(DirectState::Failed("no".into()));
        assert_eq!(shared.state(), DirectState::Failed("no".into()));
    }
}
