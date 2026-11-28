//! NVIDIA DLSS: temporal upscaling by a neural network, on GeForce RTX cards.
//!
//! Bevy has DLSS built in (its `dlss` feature, through the `dlss_wgpu`
//! crate); this module switches it on for the output camera and makes up
//! for one thing in it (see `OrderNode`).
//!
//! It is only part of builds made with the `dlss` feature (`.\build-dlss.cmd`
//! in the Snapera folder), because building it needs NVIDIA's DLSS SDK (see
//! `third_party/README.md`). A build without
//! it still has the choice in the settings and says why it isn't in use.
//!
//! It needs the Vulkan renderer (Snapera starts on it when this upscaler is
//! chosen), an RTX card with a current driver, and NVIDIA's `nvngx_dlss.dll`
//! beside `snapera-live.exe`. The build puts it there; where it's missing
//! (a copy passed on without it), Snapera can download it from NVIDIA when
//! asked to (`LibraryFetch`).
//!
//! The camera renders in high dynamic range for it, as Bevy's DLSS expects,
//! with no tone mapping afterwards, so the avatar's colors stay as they are
//! without it. Lit props can come out a touch more contrasty than usual.

use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::prelude::*;
use bevy::render::view::Hdr;

use crate::settings::RenderScale;

/// Whether this build of Snapera Live includes DLSS.
pub fn built_in() -> bool {
    cfg!(feature = "dlss")
}

/// A developer check (`SNAPERA_DLSS_DRY_RUN=1`): the camera set up as for
/// DLSS and its picture taken the same way to the output, without DLSS
/// itself (so at full size), on a PC that can't run it.
pub fn dry_run() -> bool {
    std::env::var_os("SNAPERA_DLSS_DRY_RUN").is_some()
}

/// What DLSS needs on this PC, and which of it is there (for the setup
/// prompt).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DlssNeeds {
    /// This copy of Snapera Live was built with DLSS.
    pub built_in: bool,
    /// NVIDIA's library is beside the program.
    pub library: bool,
    /// Snapera is running on the Vulkan renderer.
    pub vulkan: bool,
    /// NVIDIA's library started: the card and driver can run DLSS.
    pub available: bool,
}

impl DlssNeeds {
    pub fn ready(&self) -> bool {
        self.built_in && self.library && self.vulkan && self.available
    }

    /// Whether the card and driver could be checked yet (it takes all the
    /// rest to be in place).
    pub fn card_checked(&self) -> bool {
        self.built_in && self.library && self.vulkan
    }
}

/// NVIDIA's library, which has to sit beside the program.
pub const LIBRARY: &str = if cfg!(windows) {
    "nvngx_dlss.dll"
} else {
    "libnvidia-ngx-dlss.so.310.4.0"
};
/// NVIDIA's pages the setup prompt links to.
pub const CARDS_URL: &str = "https://www.nvidia.com/en-us/geforce/technologies/dlss/";
pub const DRIVERS_URL: &str = "https://www.nvidia.com/en-us/geforce/drivers/";

/// NVIDIA's license for the library (shown beside the download).
pub const LICENSE_URL: &str = "https://github.com/NVIDIA/DLSS/blob/v310.4.0/LICENSE.txt";

// The library Snapera fetches when it's missing: the one from the DLSS SDK
// this build was made with, straight from NVIDIA's own repository, and only
// kept if it is byte for byte that file.
#[cfg(any(feature = "dlss", test))]
const FETCH_URL: &str = if cfg!(windows) {
    "https://raw.githubusercontent.com/NVIDIA/DLSS/v310.4.0/lib/Windows_x86_64/rel/nvngx_dlss.dll"
} else {
    "https://raw.githubusercontent.com/NVIDIA/DLSS/v310.4.0/lib/Linux_x86_64/rel/libnvidia-ngx-dlss.so.310.4.0"
};
#[cfg(any(feature = "dlss", test))]
const FETCH_SHA256: &str = if cfg!(windows) {
    "e88a27b9629c1cd3a51bf25c605def1798c44d038267c520830e23d5959c985b"
} else {
    "4548c1b28a541988df7ef926b263a0668a2ee76edac652d28a5a9bbdbe4b6d94"
};
/// Its size, for the progress shown.
pub const FETCH_BYTES: u64 = if cfg!(windows) { 29_981_808 } else { 30_491_736 };

/// Where fetching NVIDIA's library stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Fetch {
    #[default]
    Idle,
    /// Bytes so far.
    Running(u64),
    /// It's beside the program now; DLSS starts with Snapera's next start.
    Done,
    Failed(String),
}

/// Fetches NVIDIA's DLSS library on a thread of its own, when asked to.
#[derive(Resource, Clone, Default)]
pub struct LibraryFetch(std::sync::Arc<std::sync::Mutex<Fetch>>);

impl LibraryFetch {
    pub fn state(&self) -> Fetch {
        self.0.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    fn set(&self, state: Fetch) {
        *self.0.lock().unwrap_or_else(|p| p.into_inner()) = state;
    }

    /// Starts the download, unless one is running.
    pub fn start(&self) {
        if matches!(self.state(), Fetch::Running(_)) {
            return;
        }
        let Some(folder) = program_folder() else {
            self.set(Fetch::Failed("Couldn't tell which folder Snapera Live is in.".into()));
            return;
        };
        self.set(Fetch::Running(0));
        let fetch = self.clone();
        std::thread::spawn(move || {
            let result = fetch_into(&folder, |done| fetch.set(Fetch::Running(done)));
            fetch.set(match result {
                Ok(()) => Fetch::Done,
                Err(why) => Fetch::Failed(why),
            });
        });
    }
}

/// Downloads the library into `folder`, checks it, and only then gives it
/// its name there.
#[cfg(feature = "dlss")]
fn fetch_into(folder: &std::path::Path, progress: impl Fn(u64)) -> Result<(), String> {
    use sha2::{Digest, Sha256};
    use std::io::{Read, Write};

    let part = folder.join(format!("{LIBRARY}.part"));
    let response = ureq::AgentBuilder::new()
        .try_proxy_from_env(true)
        .build()
        .get(FETCH_URL)
        .call()
        .map_err(|e| format!("Couldn't reach NVIDIA's download: {e}"))?;
    let mut file = std::fs::File::create(&part)
        .map_err(|e| format!("Couldn't save it in Snapera's folder ({}): {e}", folder.display()))?;
    let mut reader = response.into_reader();
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    let mut done = 0u64;
    loop {
        let n = reader.read(&mut buf).map_err(|e| format!("The download stopped: {e}"))?;
        if n == 0 {
            break;
        }
        // (Never more than the file is: something else is being sent.)
        done += n as u64;
        if done > FETCH_BYTES {
            break;
        }
        hasher.update(&buf[..n]);
        file.write_all(&buf[..n]).map_err(|e| format!("Couldn't save the download: {e}"))?;
        progress(done);
    }
    drop(file);
    let sum: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if done != FETCH_BYTES || sum != FETCH_SHA256 {
        let _ = std::fs::remove_file(&part);
        return Err("What arrived wasn't NVIDIA's DLSS library (its checksum didn't match). Try again.".into());
    }
    std::fs::rename(&part, folder.join(LIBRARY)).map_err(|e| format!("Couldn't put the library in place: {e}"))
}

#[cfg(not(feature = "dlss"))]
fn fetch_into(_folder: &std::path::Path, _progress: impl Fn(u64)) -> Result<(), String> {
    Err("This copy of Snapera Live doesn't include DLSS, so the library wouldn't be used.".into())
}

/// The folder `snapera-live.exe` is in.
pub fn program_folder() -> Option<std::path::PathBuf> {
    std::env::current_exe().ok()?.parent().map(std::path::Path::to_path_buf)
}

pub fn library_present() -> bool {
    program_folder().is_some_and(|dir| dir.join(LIBRARY).is_file())
}

/// The version a DLSS library says it is ("310.4.0"), from the file's own
/// version text. (NVIDIA writes it as "310,4,0,0".)
fn version_in(library: &[u8]) -> Option<String> {
    // Windows keeps such text two bytes a letter: the name, some padding,
    // then the value.
    let wide = |text: &str| -> Vec<u8> { text.encode_utf16().flat_map(u16::to_le_bytes).collect() };
    let key = wide("FileVersion");
    let at = library.windows(key.len()).position(|w| w == key)? + key.len();
    let letters: Vec<u16> = library[at..]
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .skip_while(|c| *c == 0)
        .take_while(|c| *c != 0)
        .take(40)
        .collect();
    let text = String::from_utf16(&letters).ok()?;
    let mut parts: Vec<&str> = text.split([',', '.']).map(str::trim).collect();
    if parts.len() < 2 || !parts.iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }
    // "310,4,0,0" reads as 310.4.0.
    if parts.len() == 4 && parts[3] == "0" {
        parts.pop();
    }
    Some(parts.join("."))
}

/// The version of the DLSS library beside the program.
pub fn library_version() -> Option<String> {
    let bytes = std::fs::read(program_folder()?.join(LIBRARY)).ok()?;
    version_in(&bytes)
}

/// Which DLSS a library is, as NVIDIA names them (DLSS 2, 3, 4…), from the
/// library's own version: 1 to 3 carry it as their first number, and
/// DLSS 4's libraries are numbered 310. None for one this doesn't know.
pub fn generation(version: &str) -> Option<u32> {
    match version.split('.').next()?.parse().ok()? {
        n @ 1..=3 => Some(n),
        310 => Some(4),
        _ => None,
    }
}

/// "DLSS 4", or "DLSS (library 400.1.0)" for a library this doesn't know.
pub fn name_of(version: &str) -> String {
    match generation(version) {
        Some(n) => format!("DLSS {n}"),
        None => format!("DLSS (library {version})"),
    }
}

/// The model (NVIDIA calls it a preset) DLSS uses for Snapera's render
/// sizes when left to choose, which Snapera does. From NVIDIA's programming
/// guide for 310.4: preset K, its transformer model, is the default for
/// Quality, Balanced and Performance. Other versions may choose otherwise,
/// so nothing is claimed for them.
pub fn default_model(version: &str) -> Option<&'static str> {
    version.starts_with("310.4").then_some("K")
}

/// Shows the program's folder in the file manager (to put the library in).
pub fn open_program_folder() {
    let Some(dir) = program_folder() else {
        return;
    };
    let program = if cfg!(windows) { "explorer" } else { "xdg-open" };
    if let Err(err) = std::process::Command::new(program).arg(&dir).spawn() {
        warn!("Could not open {}: {err}", dir.display());
    }
}

/// Whether DLSS can run here: this build has it, and the graphics card and
/// driver do too. (Known once the renderer has started on Vulkan.)
#[derive(Resource, Default, Clone, Copy, PartialEq, Eq)]
pub struct DlssAvailable(pub bool);

/// Must run before Bevy's own plugins are added: Bevy's DLSS asks for this
/// app's id while they start.
pub fn before_plugins(app: &mut App) {
    #[cfg(feature = "dlss")]
    app.insert_resource(bevy::anti_alias::dlss::DlssProjectId(bevy::asset::uuid::Uuid::from_u128(
        // Snapera Live's own id for NVIDIA's library (any fixed one).
        0x5a7e_9c14_3b62_4d0f_8e21_6f0d_b3a4_c917,
    )));
    #[cfg(not(feature = "dlss"))]
    let _ = app;
}

pub struct DlssSetupPlugin;

impl Plugin for DlssSetupPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<DlssAvailable>().init_resource::<LibraryFetch>();
    }

    #[cfg(feature = "dlss")]
    fn finish(&self, app: &mut App) {
        use bevy::anti_alias::dlss::DlssSuperResolutionSupported;
        use bevy::core_pipeline::core_3d::graph::{Core3d, Node3d};
        use bevy::render::RenderApp;
        use bevy::render::render_graph::{RenderGraphExt, ViewNodeRunner};

        // (Bevy only sets its DLSS step up when the card supports it.)
        if !app.world().contains_resource::<DlssSuperResolutionSupported>() {
            info!("DLSS: not available on this graphics card, driver or renderer");
            return;
        }
        app.insert_resource(DlssAvailable(true));
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            render_app
                .add_render_graph_node::<ViewNodeRunner<order::OrderNode>>(Core3d, order::OrderLabel)
                .add_render_graph_edges(Core3d, (Node3d::EndMainPass, order::OrderLabel, Node3d::DlssSuperResolution));
        }
    }
}

/// Sets an output camera up for DLSS at this render size.
pub fn insert(camera: &mut EntityCommands, scale: RenderScale) {
    camera.insert((Hdr, Tonemapping::None));
    #[cfg(feature = "dlss")]
    if !dry_run() {
        use bevy::anti_alias::dlss::{Dlss, DlssPerfQualityMode, DlssSuperResolutionFeature};
        // NVIDIA's modes render at the same sizes as Snapera's.
        let perf_quality_mode = match scale {
            RenderScale::Native => DlssPerfQualityMode::Dlaa,
            RenderScale::Quality => DlssPerfQualityMode::Quality,
            RenderScale::Balanced => DlssPerfQualityMode::Balanced,
            RenderScale::Performance => DlssPerfQualityMode::Performance,
        };
        camera.insert(Dlss::<DlssSuperResolutionFeature> {
            perf_quality_mode,
            reset: false,
            _phantom_data: Default::default(),
        });
    }
    #[cfg(not(feature = "dlss"))]
    let _ = scale;
}

/// Back to how the camera is without DLSS.
pub fn remove(camera: &mut EntityCommands) {
    #[cfg(feature = "dlss")]
    {
        use bevy::anti_alias::dlss::{Dlss, DlssSuperResolutionFeature};
        use bevy::camera::MainPassResolutionOverride;
        use bevy::core_pipeline::prepass::{DepthPrepass, MotionVectorPrepass};
        use bevy::render::camera::{MipBias, TemporalJitter};
        camera.remove::<(
            Dlss<DlssSuperResolutionFeature>,
            MainPassResolutionOverride,
            TemporalJitter,
            MipBias,
            DepthPrepass,
            MotionVectorPrepass,
        )>();
    }
    camera.remove::<Hdr>().insert(Tonemapping::default());
}

#[cfg(feature = "dlss")]
mod order {
    use bevy::anti_alias::dlss::{Dlss, DlssSuperResolutionFeature};
    use bevy::core_pipeline::prepass::ViewPrepassTextures;
    use bevy::ecs::query::QueryItem;
    use bevy::prelude::*;
    use bevy::render::render_graph::{NodeRunError, RenderGraphContext, RenderLabel, ViewNode};
    use bevy::render::renderer::{RenderContext, RenderDevice};
    use bevy::render::view::ViewTarget;

    #[derive(Debug, Hash, PartialEq, Eq, Clone, RenderLabel)]
    pub struct OrderLabel;

    /// Runs right before Bevy's DLSS step, to make that step see the whole
    /// picture.
    ///
    /// NVIDIA's library writes its commands for the graphics card at once,
    /// while wgpu only writes Bevy's own out when a command buffer is
    /// finished. Bevy's DLSS step shares its command buffer with the drawing
    /// of see-through things just before it, so NVIDIA's commands would run
    /// first and upscale the picture without them. (The same thing made
    /// AMD's upscaler lose a keyboard's keys; see `fsr_sdk::hand_over`.)
    ///
    /// So this finishes that command buffer here, after first putting the
    /// textures in the states DLSS reads and writes them in: Bevy's step asks
    /// for that too, but its asking would also come out after NVIDIA's
    /// commands.
    #[derive(Default)]
    pub struct OrderNode;

    impl ViewNode for OrderNode {
        type ViewQuery = (
            &'static Dlss<DlssSuperResolutionFeature>,
            &'static ViewTarget,
            &'static ViewPrepassTextures,
        );

        fn run(
            &self,
            _graph: &mut RenderGraphContext,
            render_context: &mut RenderContext,
            (_, target, prepass): QueryItem<Self::ViewQuery>,
            world: &World,
        ) -> Result<(), NodeRunError> {
            let (Some(depth), Some(motion)) = (&prepass.depth, &prepass.motion_vectors) else {
                return Ok(());
            };
            let color: &wgpu::Texture = target.main_texture();
            let output: &wgpu::Texture = target.main_texture_other();
            let depth: &wgpu::Texture = &depth.texture.texture;
            let motion: &wgpu::Texture = &motion.texture.texture;
            let reads = [color, depth, motion].map(|texture| wgpu::TextureTransition {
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
                .transition_resources(std::iter::empty(), reads.into_iter().chain(std::iter::once(write)));
            // (Adding a command buffer, even an empty one, finishes the
            // shared one first.)
            let device = world.resource::<RenderDevice>().wgpu_device();
            let empty = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("before_dlss"),
            });
            render_context.add_command_buffer(empty.finish());
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn needs_are_ready_only_when_all_are() {
        let all = DlssNeeds {
            built_in: true,
            library: true,
            vulkan: true,
            available: true,
        };
        assert!(all.ready() && all.card_checked());
        for missing in 0..4 {
            let mut n = all;
            match missing {
                0 => n.built_in = false,
                1 => n.library = false,
                2 => n.vulkan = false,
                _ => n.available = false,
            }
            assert!(!n.ready());
            // The card can only be judged once the rest is in place.
            assert_eq!(n.card_checked(), missing == 3);
        }
    }

    #[test]
    fn reads_the_librarys_version() {
        let wide = |text: &str| -> Vec<u8> { text.encode_utf16().flat_map(u16::to_le_bytes).collect() };
        let mut file = vec![7u8; 100];
        file.extend(wide("FileVersion"));
        file.extend([0, 0, 0, 0]);
        file.extend(wide("310,4,0,0"));
        file.extend([0, 0, 9, 9]);
        assert_eq!(version_in(&file).as_deref(), Some("310.4.0"));
        assert_eq!(default_model("310.4.0"), Some("K"));
        // Shown by NVIDIA's own name for it.
        assert_eq!(name_of("310.4.0"), "DLSS 4");
        assert_eq!(name_of("3.7.20"), "DLSS 3");
        assert_eq!(name_of("2.5.1"), "DLSS 2");
        // One this doesn't know: its number, not a guess.
        assert_eq!(name_of("400.1.0"), "DLSS (library 400.1.0)");
        // Another version: its number, and no claim about its model.
        let mut other = wide("FileVersion");
        other.extend([0, 0]);
        other.extend(wide("3.7.20.0"));
        other.extend([0, 0]);
        assert_eq!(version_in(&other).as_deref(), Some("3.7.20"));
        assert_eq!(default_model("3.7.20"), None);
        // No version text, or not a number: nothing, not a guess.
        assert_eq!(version_in(b"just some bytes"), None);
        let mut odd = wide("FileVersion");
        odd.extend([0, 0]);
        odd.extend(wide("beta"));
        odd.extend([0, 0]);
        assert_eq!(version_in(&odd), None);
    }

    /// Against a real library: `SNAPERA_DLSS_DLL=<file> cargo test -- --ignored real_library`.
    #[test]
    #[ignore = "needs NVIDIA's library"]
    fn reads_a_real_librarys_version() {
        let path = std::env::var("SNAPERA_DLSS_DLL").unwrap();
        assert_eq!(version_in(&std::fs::read(path).unwrap()).as_deref(), Some("310.4.0"));
    }

    #[test]
    fn the_fetched_library_is_pinned() {
        assert!(FETCH_URL.starts_with("https://raw.githubusercontent.com/NVIDIA/DLSS/v310.4.0/"));
        assert!(FETCH_URL.ends_with(LIBRARY));
        assert_eq!(FETCH_SHA256.len(), 64);
        assert!(FETCH_SHA256.bytes().all(|b| b.is_ascii_hexdigit()));
    }

    /// Really downloads it (about 30 MB): `cargo test --features dlss -- --ignored fetches`.
    #[cfg(feature = "dlss")]
    #[test]
    #[ignore = "downloads NVIDIA's library"]
    fn fetches_the_library() {
        let dir = std::env::temp_dir().join(format!("snapera-dlss-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let seen = std::sync::atomic::AtomicU64::new(0);
        fetch_into(&dir, |done| seen.store(done, std::sync::atomic::Ordering::Relaxed)).unwrap();
        assert_eq!(seen.into_inner(), FETCH_BYTES);
        assert_eq!(std::fs::metadata(dir.join(LIBRARY)).unwrap().len(), FETCH_BYTES);
        assert!(!dir.join(format!("{LIBRARY}.part")).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
