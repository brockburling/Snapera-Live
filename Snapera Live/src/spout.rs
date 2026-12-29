//! Spout2 output (Windows): the output as a texture other apps on the same
//! computer can show, with real transparency. OBS reads it with the
//! "Spout2 Capture" source (from the obs-spout2 plugin); many VJ and
//! streaming tools read it natively.
//!
//! Spout's way of sharing, written out here so no Spout DLL is needed:
//! - a DirectX 11 texture made shareable, whose handle other apps open;
//! - shared memory named after the sender, holding that handle with the
//!   texture's size and format;
//! - shared memory `SpoutSenderNames` (the list of senders) and
//!   `ActiveSenderName`;
//! - a mutex `<name>_SpoutAccessMutex` held while the texture is written,
//!   and a semaphore `<name>_Count_Semaphore` that counts frames.
//!
//! Frames get there one of two ways. With the Vulkan renderer (the one
//! Snapera runs on wherever the graphics driver has Vulkan, whichever
//! upscaler is chosen), the output is copied into the shared texture on the
//! graphics card itself (see `spout_direct`). Otherwise (DirectX 12, on a
//! PC without Vulkan), or where that can't be set up, the way the
//! virtual camera's do: each output frame is copied off the graphics card
//! and into the shared texture. Spout can't tell whether anything is
//! receiving, so either runs for as long as the setting is on.
//!
//! On other systems this module only reports that Spout is unsupported.

use std::sync::{Arc, Mutex};

use bevy::prelude::*;
use bevy::render::gpu_readback::{Readback, ReadbackComplete};

use bevy::render::renderer::RenderAdapterInfo;

use crate::output::OutputImage;
use crate::persist::AppSettings;
use crate::spout_direct::{self, DirectLink, DirectShared, DirectState};

/// Spout's shared texture at this size (made, or made again, as needed):
/// the handle other apps, and Vulkan, open it by.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn direct_target(width: u32, height: u32) -> Result<u32, String> {
    platform::direct_target(width, height)
}

/// A frame was written into the shared texture on the graphics card.
pub fn direct_sent() {
    platform::direct_sent();
}

/// The name receivers list this sender under.
pub const SENDER_NAME: &str = "Snapera Live";

/// Where the sender stands, for the interface.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum SpoutStatus {
    #[default]
    Off,
    /// Sharing frames of this size; `direct`: without copying them off the
    /// graphics card.
    Sending { width: u32, height: u32, direct: bool },
    Failed(String),
    /// Not Windows.
    Unsupported,
}

#[derive(Resource, Clone, Default)]
pub struct Spout(Arc<Mutex<SpoutStatus>>, DirectShared);

impl Spout {
    /// Why frames are being copied off the graphics card though the renderer
    /// could share them without (none: they aren't, or it couldn't).
    pub fn copy_reason(&self) -> Option<String> {
        match self.1.state() {
            DirectState::Failed(why) => Some(why),
            _ if spout_direct::guard::failed_last_time() && !spout_direct::dry_run() => Some(
                "Snapera closed unexpectedly while setting it up last time (it tries again at the next start)".into(),
            ),
            _ => None,
        }
    }

    pub fn status(&self) -> SpoutStatus {
        self.0.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    fn set(&self, status: SpoutStatus) {
        let mut now = self.0.lock().unwrap_or_else(|p| p.into_inner());
        if *now != status {
            *now = status;
        }
    }
}

/// Why frames are copied on a PC that runs Snapera on DirectX 12.
const NO_VULKAN: &str = "this PC's graphics driver has no Vulkan, which it needs";

pub struct SpoutPlugin;

impl Plugin for SpoutPlugin {
    fn build(&self, app: &mut App) {
        let spout = Spout::default();
        if !platform::SUPPORTED {
            spout.set(SpoutStatus::Unsupported);
        }
        app.insert_resource(DirectLink {
            on: false,
            output: Handle::default(),
            shared: spout.1.clone(),
        })
        .insert_resource(spout)
        .init_resource::<FrameLink>()
        .add_systems(Update, follow_setting);
    }
}

/// The readback that copies output frames off the GPU while Spout is on.
#[derive(Resource, Default)]
struct FrameLink {
    readback: Option<Entity>,
    /// Spout was on at the last look.
    sending: bool,
}

#[derive(Component)]
struct SpoutReadback;

#[allow(clippy::too_many_arguments)]
fn follow_setting(
    mut commands: Commands,
    settings: Res<AppSettings>,
    spout: Res<Spout>,
    output: Res<OutputImage>,
    adapter: Option<Res<RenderAdapterInfo>>,
    mut link: ResMut<FrameLink>,
    mut direct: ResMut<DirectLink>,
    readbacks: Query<Entity, With<SpoutReadback>>,
    time: Res<Time<Real>>,
    mut forgiven: Local<bool>,
) {
    // After a failed start, this one copies; once it has run a while, the
    // next start tries without the copy again.
    if !*forgiven && time.elapsed_secs_f64() > spout_direct::guard::TRY_AGAIN_AFTER {
        *forgiven = true;
        if spout_direct::guard::failed_last_time() && !spout_direct::dry_run() {
            spout_direct::guard::forgive();
        }
    }
    let wanted = settings.output.spout && (platform::SUPPORTED || spout_direct::dry_run());
    // Without the copy where that can be: the Vulkan renderer, and no
    // trouble with it this time or the last.
    let adapter_known = adapter.is_some();
    let vulkan = adapter.is_some_and(|a| a.backend == wgpu::Backend::Vulkan);
    let state = spout.1.state();
    let failed = matches!(state, DirectState::Failed(_))
        || (spout_direct::guard::failed_last_time() && !spout_direct::dry_run() && state == DirectState::Idle);
    let go_direct = wanted && vulkan && !failed;
    if wanted && !vulkan && adapter_known && state == DirectState::Idle {
        // (Said once, so the Spout card can say why frames are copied.)
        spout.1.set(DirectState::Failed(NO_VULKAN.into()));
    }
    if direct.on != go_direct || direct.output != output.handle {
        direct.on = go_direct;
        direct.output = output.handle.clone();
    }
    if !wanted && matches!(state, DirectState::Sending { .. }) {
        spout.1.set(DirectState::Idle);
    }
    if let (true, DirectState::Sending { width, height }) = (go_direct, &state) {
        spout.set(SpoutStatus::Sending {
            width: *width,
            height: *height,
            direct: true,
        });
    }
    let copy = wanted && !go_direct && platform::SUPPORTED;
    match (copy, link.readback) {
        (true, None) => {
            let entity = commands
                .spawn((SpoutReadback, Readback::texture(output.handle.clone())))
                .observe(send_frame)
                .id();
            link.readback = Some(entity);
            info!("Spout: sending the output as \"{SENDER_NAME}\", copying each frame");
        }
        (false, Some(entity)) => {
            if readbacks.contains(entity) {
                commands.entity(entity).despawn();
            }
            link.readback = None;
        }
        _ => {}
    }
    // Switched off: the sender goes, once.
    if !wanted && link.sending {
        platform::stop();
        spout.set(if platform::SUPPORTED { SpoutStatus::Off } else { SpoutStatus::Unsupported });
        info!("Spout: stopped");
    }
    link.sending = wanted;
}

/// How the rows of a read-back frame lie: the bytes from one row to the
/// next, or none if the data doesn't fit the size. (The GPU pads rows to
/// 256 bytes.)
fn row_pitch(width: u32, height: u32, len: usize) -> Option<usize> {
    let row = width as usize * 4;
    let padded = row.div_ceil(256) * 256;
    let rows = height as usize;
    if rows == 0 || row == 0 {
        None
    } else if len == row * rows {
        Some(row)
    } else if len >= padded * (rows - 1) + row {
        Some(padded)
    } else {
        None
    }
}

/// Passes one read-back frame (BGRA) to the shared texture.
fn send_frame(event: On<ReadbackComplete>, output: Res<OutputImage>, spout: Res<Spout>, settings: Res<AppSettings>) {
    if !settings.output.spout {
        return;
    }
    let (w, h) = (output.width, output.height);
    let Some(pitch) = row_pitch(w, h, event.data.len()) else {
        return;
    };
    match platform::send(w, h, &event.data, pitch) {
        Ok(()) => spout.set(SpoutStatus::Sending {
            width: w,
            height: h,
            direct: false,
        }),
        Err(why) => {
            if spout.status() != SpoutStatus::Failed(why.clone()) {
                warn!("Spout: {why}");
            }
            spout.set(SpoutStatus::Failed(why));
        }
    }
}

/// The list of sender names as Spout keeps it in shared memory: 256 bytes a
/// name, in order, the rest zero.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
mod names {
    use std::collections::BTreeSet;

    pub const NAME_LEN: usize = 256;

    pub fn read(buffer: &[u8]) -> BTreeSet<String> {
        buffer
            .as_chunks::<NAME_LEN>()
            .0
            .iter()
            .map(|slot| {
                let end = slot.iter().position(|b| *b == 0).unwrap_or(NAME_LEN);
                String::from_utf8_lossy(&slot[..end]).into_owned()
            })
            .take_while(|name| !name.is_empty())
            .collect()
    }

    pub fn write(names: &BTreeSet<String>, buffer: &mut [u8]) {
        buffer.fill(0);
        for (slot, name) in buffer.as_chunks_mut::<NAME_LEN>().0.iter_mut().zip(names) {
            let bytes = name.as_bytes();
            let n = bytes.len().min(NAME_LEN - 1);
            slot[..n].copy_from_slice(&bytes[..n]);
        }
    }

    /// The sender's record: the texture's handle, size and format, then 256
    /// bytes of description (the sending program's path) and an id.
    pub fn info(handle: u32, width: u32, height: u32, format: u32, description: &str) -> [u8; 280] {
        let mut out = [0u8; 280];
        for (i, value) in [handle, width, height, format, 0].into_iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let text = description.as_bytes();
        let n = text.len().min(255);
        out[20..20 + n].copy_from_slice(&text[..n]);
        out
    }
}

#[cfg(windows)]
mod platform {
    use std::collections::BTreeSet;
    use std::ffi::{CString, c_void};
    use std::sync::Mutex;

    use windows::Win32::Foundation::{CloseHandle, HANDLE, HMODULE, INVALID_HANDLE_VALUE, WAIT_ABANDONED, WAIT_OBJECT_0};
    use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
    use windows::Win32::Graphics::Direct3D11::{
        D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_RESOURCE_MISC_SHARED,
        D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext,
        ID3D11Texture2D,
    };
    use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
    use windows::Win32::Graphics::Dxgi::IDXGIResource;
    use windows::Win32::System::Memory::{
        CreateFileMappingA, FILE_MAP_ALL_ACCESS, MEMORY_BASIC_INFORMATION, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile,
        PAGE_READWRITE, UnmapViewOfFile, VirtualQuery,
    };
    use windows::Win32::System::Threading::{CreateMutexA, CreateSemaphoreA, ReleaseMutex, ReleaseSemaphore, WaitForSingleObject};
    use windows::core::{Interface, PCSTR};

    use super::{SENDER_NAME, names};

    pub const SUPPORTED: bool = true;

    /// Spout's default for the most senders in the list.
    const MAX_SENDERS: usize = 64;

    /// Shared memory with Spout's lock beside it (`<name>_mutex`).
    struct Memory {
        map: HANDLE,
        view: MEMORY_MAPPED_VIEW_ADDRESS,
        mutex: HANDLE,
        len: usize,
    }

    impl Memory {
        /// Creates it, or opens it if another app has.
        fn open(name: &str, len: usize) -> Result<Self, String> {
            let c_name = CString::new(name).map_err(|e| e.to_string())?;
            let lock_name = CString::new(format!("{name}_mutex")).map_err(|e| e.to_string())?;
            // SAFETY: plain Win32 calls with valid, NUL-terminated names;
            // every handle is checked before use and closed in `drop`.
            unsafe {
                let map = CreateFileMappingA(
                    INVALID_HANDLE_VALUE,
                    None,
                    PAGE_READWRITE,
                    0,
                    len as u32,
                    PCSTR(c_name.as_ptr().cast()),
                )
                .map_err(|e| format!("couldn't create the shared memory {name}: {e}"))?;
                let view = MapViewOfFile(map, FILE_MAP_ALL_ACCESS, 0, 0, 0);
                if view.Value.is_null() {
                    let _ = CloseHandle(map);
                    return Err(format!("couldn't open the shared memory {name}"));
                }
                // (One another app made may be smaller than asked for.)
                let mut region = MEMORY_BASIC_INFORMATION::default();
                let got = VirtualQuery(Some(view.Value), &mut region, size_of::<MEMORY_BASIC_INFORMATION>());
                let len = if got == 0 { len } else { len.min(region.RegionSize) };
                let mutex = match CreateMutexA(None, false, PCSTR(lock_name.as_ptr().cast())) {
                    Ok(mutex) => mutex,
                    Err(e) => {
                        let _ = UnmapViewOfFile(view);
                        let _ = CloseHandle(map);
                        return Err(format!("couldn't create the lock of {name}: {e}"));
                    }
                };
                Ok(Self { map, view, mutex, len })
            }
        }

        /// Runs `change` on the bytes, holding Spout's lock (waited for at
        /// most 67 ms, as Spout does).
        fn with<R>(&self, change: impl FnOnce(&mut [u8]) -> R) -> Option<R> {
            // SAFETY: the view is `len` bytes long and stays mapped while
            // `self` lives; the lock keeps other Spout apps out meanwhile.
            unsafe {
                let waited = WaitForSingleObject(self.mutex, 67);
                if waited != WAIT_OBJECT_0 && waited != WAIT_ABANDONED {
                    return None;
                }
                let bytes = std::slice::from_raw_parts_mut(self.view.Value.cast::<u8>(), self.len);
                let result = change(bytes);
                let _ = ReleaseMutex(self.mutex);
                Some(result)
            }
        }
    }

    impl Drop for Memory {
        fn drop(&mut self) {
            // SAFETY: these are the handles `open` made, closed once.
            unsafe {
                let _ = UnmapViewOfFile(self.view);
                let _ = CloseHandle(self.map);
                let _ = CloseHandle(self.mutex);
            }
        }
    }

    struct Sender {
        // (Kept so the texture's device outlives it.)
        _device: ID3D11Device,
        context: ID3D11DeviceContext,
        texture: ID3D11Texture2D,
        /// The handle the texture is shared by.
        handle: u32,
        size: (u32, u32),
        info: Memory,
        list: Memory,
        active: Memory,
        access: HANDLE,
        count: HANDLE,
    }

    // SAFETY: the sender is only ever touched under the `SENDER` mutex, so
    // its DirectX context (which isn't thread-safe by itself) is used by one
    // thread at a time; the device and the Win32 handles may be used from
    // any thread.
    unsafe impl Send for Sender {}

    static SENDER: Mutex<Option<Sender>> = Mutex::new(None);

    fn device() -> Result<(ID3D11Device, ID3D11DeviceContext), String> {
        let mut last = String::new();
        // The graphics card; failing that, Windows' software renderer.
        for kind in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
            let (mut device, mut context) = (None, None);
            // SAFETY: the out-pointers are valid for the call.
            let made = unsafe {
                D3D11CreateDevice(
                    None,
                    kind,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    None,
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    Some(&mut context),
                )
            };
            match (made, device, context) {
                (Ok(()), Some(device), Some(context)) => return Ok((device, context)),
                (Err(e), ..) => last = e.to_string(),
                _ => last = "no device".into(),
            }
        }
        Err(format!("couldn't start DirectX 11 for Spout: {last}"))
    }

    /// A shareable texture, and the handle other apps open it by.
    fn texture(device: &ID3D11Device, width: u32, height: u32) -> Result<(ID3D11Texture2D, u32), String> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: D3D11_RESOURCE_MISC_SHARED.0 as u32,
        };
        let mut made = None;
        // SAFETY: `desc` and the out-pointer are valid for the call.
        unsafe { device.CreateTexture2D(&desc, None, Some(&mut made)) }
            .map_err(|e| format!("couldn't make the shared texture: {e}"))?;
        let texture = made.ok_or("couldn't make the shared texture")?;
        let resource: IDXGIResource = texture.cast().map_err(|e| e.to_string())?;
        // SAFETY: a plain COM call on a live object.
        let handle = unsafe { resource.GetSharedHandle() }.map_err(|e| format!("couldn't share the texture: {e}"))?;
        // (Spout passes the handle as 32 bits: shared handles fit.)
        Ok((texture, handle.0 as usize as u32))
    }

    fn named(name: String) -> Result<CString, String> {
        CString::new(name).map_err(|e| e.to_string())
    }

    impl Sender {
        fn start(width: u32, height: u32) -> Result<Self, String> {
            let (device, context) = device()?;
            let (texture, handle) = texture(&device, width, height)?;
            let list = Memory::open("SpoutSenderNames", MAX_SENDERS * names::NAME_LEN)?;
            let active = Memory::open("ActiveSenderName", names::NAME_LEN)?;
            let info = Memory::open(SENDER_NAME, 280)?;
            let access_name = named(format!("{SENDER_NAME}_SpoutAccessMutex"))?;
            let count_name = named(format!("{SENDER_NAME}_Count_Semaphore"))?;
            // SAFETY: plain Win32 calls with valid, NUL-terminated names.
            let (access, count) = unsafe {
                let access = CreateMutexA(None, false, PCSTR(access_name.as_ptr().cast()))
                    .map_err(|e| format!("couldn't create Spout's texture lock: {e}"))?;
                // (Starts at 1 and goes up one a frame, as Spout's does.)
                let count = CreateSemaphoreA(None, 1, i32::MAX, PCSTR(count_name.as_ptr().cast())).unwrap_or_default();
                (access, count)
            };
            let sender = Self {
                _device: device,
                context,
                texture,
                handle,
                size: (width, height),
                info,
                list,
                active,
                access,
                count,
            };
            sender.announce(handle);
            // On the list, and the one receivers pick by default.
            sender.list.with(|bytes| {
                let mut all = names::read(bytes);
                if all.insert(SENDER_NAME.to_owned()) {
                    names::write(&all, bytes);
                }
            });
            sender.active.with(|bytes| {
                bytes.fill(0);
                bytes[..SENDER_NAME.len()].copy_from_slice(SENDER_NAME.as_bytes());
            });
            Ok(sender)
        }

        /// Writes the texture's handle and size where receivers look.
        fn announce(&self, handle: u32) {
            let program = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
            let record = names::info(handle, self.size.0, self.size.1, DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32, &program);
            self.info.with(|bytes| {
                let n = bytes.len().min(record.len());
                bytes[..n].copy_from_slice(&record[..n]);
            });
        }

        fn resize(&mut self, width: u32, height: u32) -> Result<(), String> {
            let (texture, handle) = texture(&self._device, width, height)?;
            self.texture = texture;
            self.handle = handle;
            self.size = (width, height);
            self.announce(handle);
            Ok(())
        }

        fn write(&self, data: &[u8], pitch: usize) {
            // SAFETY: `data` holds `height` rows `pitch` bytes apart, each at
            // least `width * 4` long (checked by `row_pitch`), which is what
            // UpdateSubresource reads for this texture.
            unsafe {
                // Receivers wait on this lock while they read.
                let waited = WaitForSingleObject(self.access, 67);
                if waited != WAIT_OBJECT_0 && waited != WAIT_ABANDONED {
                    return;
                }
                self.context
                    .UpdateSubresource(&self.texture, 0, None, data.as_ptr().cast::<c_void>(), pitch as u32, 0);
                self.context.Flush();
                self.count_frame();
                let _ = ReleaseMutex(self.access);
            }
        }

        /// One more frame. (Taking one and giving two back is how Spout
        /// counts.)
        fn count_frame(&self) {
            // SAFETY: a handle `start` made, or an invalid one that's left
            // alone.
            unsafe {
                if !self.count.is_invalid() && WaitForSingleObject(self.count, 0) == WAIT_OBJECT_0 {
                    let _ = ReleaseSemaphore(self.count, 2, None);
                }
            }
        }
    }

    impl Drop for Sender {
        fn drop(&mut self) {
            // Off the list; if it was the default, another one is.
            let left: BTreeSet<String> = self
                .list
                .with(|bytes| {
                    let mut all = names::read(bytes);
                    all.remove(SENDER_NAME);
                    names::write(&all, bytes);
                    all
                })
                .unwrap_or_default();
            self.active.with(|bytes| {
                let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
                if &bytes[..end] == SENDER_NAME.as_bytes() {
                    bytes.fill(0);
                    if let Some(next) = left.iter().next() {
                        let n = next.len().min(bytes.len() - 1);
                        bytes[..n].copy_from_slice(&next.as_bytes()[..n]);
                    }
                }
            });
            self.info.with(|bytes| bytes.fill(0));
            // SAFETY: the handles `start` made, closed once.
            unsafe {
                let _ = CloseHandle(self.access);
                if !self.count.is_invalid() {
                    let _ = CloseHandle(self.count);
                }
            }
        }
    }

    pub fn send(width: u32, height: u32, data: &[u8], pitch: usize) -> Result<(), String> {
        let mut guard = SENDER.lock().unwrap_or_else(|p| p.into_inner());
        if guard.is_none() {
            *guard = Some(Sender::start(width, height)?);
        }
        let sender = guard.as_mut().ok_or("no sender")?;
        if sender.size != (width, height) {
            sender.resize(width, height)?;
        }
        sender.write(data, pitch);
        Ok(())
    }

    pub fn stop() {
        *SENDER.lock().unwrap_or_else(|p| p.into_inner()) = None;
    }

    pub fn direct_target(width: u32, height: u32) -> Result<u32, String> {
        let mut guard = SENDER.lock().unwrap_or_else(|p| p.into_inner());
        if guard.is_none() {
            *guard = Some(Sender::start(width, height)?);
        }
        let sender = guard.as_mut().ok_or("no sender")?;
        if sender.size != (width, height) {
            sender.resize(width, height)?;
        }
        Ok(sender.handle)
    }

    pub fn direct_sent() {
        if let Some(sender) = SENDER.lock().unwrap_or_else(|p| p.into_inner()).as_ref() {
            sender.count_frame();
        }
    }
}

#[cfg(not(windows))]
mod platform {
    pub const SUPPORTED: bool = false;

    pub fn send(_width: u32, _height: u32, _data: &[u8], _pitch: usize) -> Result<(), String> {
        Err("Spout needs Windows".into())
    }

    pub fn stop() {}

    #[allow(dead_code)]
    pub fn direct_target(_width: u32, _height: u32) -> Result<u32, String> {
        Err("Spout needs Windows".into())
    }

    pub fn direct_sent() {}
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn keeps_the_sender_list_the_way_spout_does() {
        let mut buffer = vec![0u8; 64 * names::NAME_LEN];
        assert!(names::read(&buffer).is_empty());
        let mut all = BTreeSet::from(["Zeta".to_owned(), SENDER_NAME.to_owned()]);
        names::write(&all, &mut buffer);
        // In order, one name per 256 bytes, zero after.
        assert_eq!(&buffer[..13], b"Snapera Live\0");
        assert_eq!(&buffer[256..261], b"Zeta\0");
        assert!(buffer[512..].iter().all(|b| *b == 0));
        assert_eq!(names::read(&buffer), all);
        // Taking one off leaves no leftovers.
        all.remove(SENDER_NAME);
        names::write(&all, &mut buffer);
        assert_eq!(names::read(&buffer), BTreeSet::from(["Zeta".to_owned()]));
        assert!(buffer[256..].iter().all(|b| *b == 0));
    }

    #[test]
    fn writes_the_senders_record() {
        let record = names::info(0x4000_0A42, 1920, 1080, 87, "C:\\Snapera\\snapera-live.exe");
        assert_eq!(record.len(), 280);
        assert_eq!(&record[..4], &0x4000_0A42u32.to_le_bytes());
        assert_eq!(&record[4..8], &1920u32.to_le_bytes());
        assert_eq!(&record[8..12], &1080u32.to_le_bytes());
        assert_eq!(&record[12..16], &87u32.to_le_bytes());
        assert_eq!(&record[16..20], &[0; 4]);
        assert_eq!(&record[20..47], b"C:\\Snapera\\snapera-live.exe");
        assert!(record[47..].iter().all(|b| *b == 0));
    }

    #[test]
    fn finds_how_read_back_rows_lie() {
        // 1280 wide: rows are 5120 bytes, a multiple of 256 already.
        assert_eq!(row_pitch(1280, 720, 1280 * 4 * 720), Some(5120));
        // 1000 wide: 4000 bytes a row, padded to 4096.
        assert_eq!(row_pitch(1000, 10, 4096 * 10), Some(4096));
        assert_eq!(row_pitch(1000, 10, 4000 * 10), Some(4000));
        // (The last row may come without its padding.)
        assert_eq!(row_pitch(1000, 10, 4096 * 9 + 4000), Some(4096));
        // Data for another size is left alone.
        assert_eq!(row_pitch(1000, 10, 1234), None);
        assert_eq!(row_pitch(0, 0, 0), None);
    }

    #[test]
    fn systems_have_no_conflicts() {
        crate::system_check::assert_valid((follow_setting,));
    }
}
