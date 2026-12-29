//! Snapera Camera, the virtual camera (Windows 11).
//!
//! - Installing (once): Snapera starts a copy of itself as administrator with
//!   `--install-camera`, which copies the camera DLL to `%ProgramData%\Snapera`
//!   and registers it (see `snapera_vcam_shared::win`).
//! - Turning it on: a background thread creates the camera with Windows and
//!   keeps it alive while the setting is on. It exists only while Snapera runs.
//! - Frames: when an app is using the camera, the DLL creates shared memory
//!   and keeps a heartbeat in it. Only then does Snapera copy each output frame
//!   off the GPU and into the shared memory. Unused, it costs nothing.
//!
//! On other systems this module only reports that the camera is unsupported.

use std::sync::{Arc, Mutex};

use bevy::prelude::*;
use bevy::render::gpu_readback::{Readback, ReadbackComplete};

use crate::output::{OutputImage, OutputOnly};
use crate::persist::AppSettings;

/// What the control panel shows about the camera.
#[derive(Clone, Debug, Default)]
pub struct VcamStatus {
    /// This Windows version can host a software camera.
    pub supported: bool,
    pub installed: bool,
    /// The camera exists (Snapera created it with Windows).
    pub running: bool,
    /// An app is reading frames right now.
    pub in_use: bool,
    /// Install/uninstall in progress.
    pub busy: bool,
    pub message: String,
    /// What went wrong installing or uninstalling, kept until the next try
    /// (the message above is rewritten by the camera thread).
    pub problem: Option<String>,
}

#[derive(Default)]
struct Shared {
    status: VcamStatus,
    want_on: bool,
}

/// Shared between the app and the camera control thread.
#[derive(Resource, Clone, Default)]
pub struct Vcam(Arc<Mutex<Shared>>);

impl Vcam {
    fn lock(&self) -> std::sync::MutexGuard<'_, Shared> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn status(&self) -> VcamStatus {
        self.lock().status.clone()
    }

    fn set_wanted(&self, on: bool) {
        self.lock().want_on = on;
    }
}

pub struct VcamPlugin;

impl Plugin for VcamPlugin {
    fn build(&self, app: &mut App) {
        let vcam = Vcam::default();
        platform::spawn_control_thread(vcam.clone());
        app.insert_resource(vcam)
            .init_resource::<FrameLink>()
            .init_resource::<OutputOnly>()
            .add_systems(Update, (follow_setting, link_frames));
    }
}

/// Whether the camera should be on: by its setting, and never while the
/// window shows only the output (that's the OBS window way).
fn camera_wanted(setting: bool, output_only: bool) -> bool {
    setting && !output_only
}

fn follow_setting(settings: Res<AppSettings>, only: Res<OutputOnly>, vcam: Res<Vcam>) {
    if settings.is_changed() || only.is_changed() {
        vcam.set_wanted(camera_wanted(settings.output.virtual_camera, only.0));
    }
}

/// Install or uninstall, from the control panel. Shows the UAC prompt.
pub fn install(vcam: &Vcam, install: bool) {
    if install && let Some(why) = missing_camera_file() {
        vcam.lock().status.problem = Some(why);
        return;
    }
    platform::install(vcam.clone(), install);
}

/// Started from inside the zip: Windows runs just the program from a
/// temporary folder, without the files beside it (the camera, DLSS, the
/// starter avatar). Says so, to show at the top of the window.
pub fn run_from_zip() -> Option<&'static str> {
    static NOTE: std::sync::OnceLock<Option<&'static str>> = std::sync::OnceLock::new();
    *NOTE.get_or_init(|| {
        let exe = std::env::current_exe().ok()?;
        let dir = exe.parent()?;
        let temp = std::env::temp_dir();
        let lower = |p: &std::path::Path| p.to_string_lossy().to_lowercase();
        let in_temp = lower(dir).starts_with(&lower(&temp));
        let alone = !dir.join(snapera_vcam_shared::DLL_NAME).exists();
        (in_temp && alone).then_some(
            "Snapera Live is running from inside its zip, so some of its files are missing. \
             Close it, right-click the zip and choose \"Extract All…\", then start \
             Snapera Live.exe from the extracted folder.",
        )
    })
}

/// Why the camera can't be installed from here, if the file it installs
/// isn't beside the program.
fn missing_camera_file() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    if dir.join(snapera_vcam_shared::DLL_NAME).exists() {
        return None;
    }
    Some(match run_from_zip() {
        Some(note) => note.to_owned(),
        None => format!(
            "{} is missing beside Snapera Live.exe. Download Snapera Live again and extract all of its files.",
            snapera_vcam_shared::DLL_NAME
        ),
    })
}

/// Opens the camera's log in Notepad (or its folder if there's no log yet).
pub fn open_log() {
    platform::open_log();
}

/// The link to the camera's shared memory, and the readback that copies
/// output frames off the GPU while an app uses the camera.
#[derive(Resource, Default)]
struct FrameLink {
    readback: Option<Entity>,
    last_check: f64,
}

#[derive(Component)]
struct CameraReadback;

#[allow(clippy::too_many_arguments)]
fn link_frames(
    mut commands: Commands,
    time: Res<Time>,
    settings: Res<AppSettings>,
    only: Res<OutputOnly>,
    vcam: Res<Vcam>,
    output: Res<OutputImage>,
    mut link: ResMut<FrameLink>,
    readbacks: Query<Entity, With<CameraReadback>>,
) {
    // Check twice a second whether an app is reading frames.
    let now = time.elapsed_secs_f64();
    if now - link.last_check < 0.5 {
        return;
    }
    link.last_check = now;
    let wanted = camera_wanted(settings.output.virtual_camera, only.0) && platform::reader_alive();
    {
        let mut shared = vcam.lock();
        shared.status.in_use = wanted;
    }
    match (wanted, link.readback) {
        (true, None) => {
            let entity = commands
                .spawn((CameraReadback, Readback::texture(output.handle.clone())))
                .observe(send_frame)
                .id();
            link.readback = Some(entity);
            info!("Snapera Camera: an app is using the camera, sending frames");
        }
        (false, Some(entity)) => {
            if readbacks.contains(entity) {
                commands.entity(entity).despawn();
            }
            link.readback = None;
            info!("Snapera Camera: no app is using the camera");
        }
        _ => {}
    }
}

/// The most the camera carries (its shared memory is this big).
const MOST: (u32, u32) = (snapera_vcam_shared::frames::MAX_WIDTH, snapera_vcam_shared::frames::MAX_HEIGHT);

/// The size a picture is sent at: as it is when it fits the camera, else
/// made smaller to fit, keeping its shape (even numbers, for video).
pub(crate) fn camera_size(w: u32, h: u32) -> (u32, u32) {
    if w <= MOST.0 && h <= MOST.1 {
        return (w, h);
    }
    let scale = (MOST.0 as f32 / w as f32).min(MOST.1 as f32 / h as f32);
    let even = |v: f32| ((v.round() as u32) & !1).max(2);
    (even(w as f32 * scale).min(MOST.0), even(h as f32 * scale).min(MOST.1))
}

/// A BGRA picture made smaller: each new pixel is a blend of the four old
/// ones around where it falls. `stride` is the bytes from one row of the
/// old picture to the next (rows read back off the graphics card are
/// padded).
pub(crate) fn shrunk(src: &[u8], w: u32, h: u32, stride: usize, to: (u32, u32)) -> Vec<u8> {
    let (w, h, tw, th) = (w as usize, h as usize, to.0 as usize, to.1 as usize);
    let mut out = vec![0u8; tw * th * 4];
    // 8 bits of fraction: whole numbers only in the loop.
    let (step_x, step_y) = ((w << 8) / tw, (h << 8) / th);
    for y in 0..th {
        let fy = (y * step_y + step_y / 2).saturating_sub(128);
        let (y0, wy) = ((fy >> 8).min(h - 1), fy & 255);
        let y1 = (y0 + 1).min(h - 1);
        let (top, bottom) = (&src[y0 * stride..], &src[y1 * stride..]);
        let row = &mut out[y * tw * 4..(y + 1) * tw * 4];
        for (x, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let fx = (x * step_x + step_x / 2).saturating_sub(128);
            let (x0, wx) = ((fx >> 8).min(w - 1), fx & 255);
            let x1 = (x0 + 1).min(w - 1);
            for c in 0..4 {
                let a = top[x0 * 4 + c] as usize * (256 - wx) + top[x1 * 4 + c] as usize * wx;
                let b = bottom[x0 * 4 + c] as usize * (256 - wx) + bottom[x1 * 4 + c] as usize * wx;
                px[c] = ((a * (256 - wy) + b * wy) >> 16) as u8;
            }
        }
    }
    out
}

/// Copies one read-back frame (BGRA, rows padded to 256 bytes) to the
/// camera. An output bigger than the camera carries (1920 by 1080) is made
/// smaller on the way: before 1.4.0 such frames were dropped without a
/// word, and the camera showed nothing at all.
fn send_frame(event: On<ReadbackComplete>, output: Res<OutputImage>) {
    let (w, h) = (output.width, output.height);
    let row = w as usize * 4;
    let padded = row.div_ceil(256) * 256;
    let data = &event.data;
    let stride = if data.len() == row * h as usize {
        row
    } else if data.len() >= padded * h as usize {
        padded
    } else {
        return;
    };
    let to = camera_size(w, h);
    if to != (w, h) {
        platform::write_frame(to.0, to.1, &shrunk(data, w, h, stride, to));
    } else if stride == row {
        platform::write_frame(w, h, data);
    } else {
        let mut tight = Vec::with_capacity(row * h as usize);
        for y in 0..h as usize {
            tight.extend_from_slice(&data[y * stride..y * stride + row]);
        }
        platform::write_frame(w, h, &tight);
    }
}

/// Handles `--install-camera` / `--uninstall-camera` when Snapera is started
/// as administrator for that. Returns the exit code, or None for a normal start.
pub fn handle_command_line() -> Option<i32> {
    let arg = std::env::args().nth(1)?;
    match arg.as_str() {
        "--install-camera" => Some(platform::install_here(true)),
        "--uninstall-camera" => Some(platform::install_here(false)),
        _ => None,
    }
}

#[cfg(windows)]
mod platform {
    use std::sync::Mutex;
    use std::time::Duration;

    use snapera_vcam_shared::frames::alive;
    use snapera_vcam_shared::win::{self, SharedFrames, VirtualCamera};

    use super::Vcam;

    /// The camera's shared memory, opened when the DLL has created it.
    static FRAMES: Mutex<Option<SharedFrames>> = Mutex::new(None);
    static LAST_OPEN: Mutex<u64> = Mutex::new(0);

    fn frames() -> std::sync::MutexGuard<'static, Option<SharedFrames>> {
        FRAMES.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// True when an app is reading frames (the DLL's heartbeat is fresh).
    pub fn reader_alive() -> bool {
        let now = win::now_ms();
        let mut guard = frames();
        if guard.is_none() {
            let mut last = LAST_OPEN.lock().unwrap_or_else(|p| p.into_inner());
            if now.saturating_sub(*last) < 1000 {
                return false;
            }
            *last = now;
            *guard = win::open_shared_frames().ok();
        }
        guard
            .as_ref()
            .is_some_and(|f| alive(f.frames.reader_heartbeat(), now, 2000))
    }

    pub fn write_frame(w: u32, h: u32, bgra: &[u8]) {
        if let Some(f) = frames().as_ref() {
            f.frames.write(w, h, bgra, win::now_ms());
        }
    }

    fn refresh(vcam: &Vcam) {
        let supported = win::camera_supported();
        let installed = win::installed_dll().is_some();
        let mut s = vcam.lock();
        s.status.supported = supported;
        s.status.installed = installed;
    }

    /// Keeps the camera created while it is wanted and installed. The camera
    /// object must stay on one thread, so it lives here.
    pub fn spawn_control_thread(vcam: Vcam) {
        let spawned = std::thread::Builder::new()
            .name("virtual-camera".into())
            .spawn(move || {
                let mut camera: Option<VirtualCamera> = None;
                let mut last_error = String::new();
                loop {
                    refresh(&vcam);
                    let (want, status) = {
                        let s = vcam.lock();
                        (s.want_on, s.status.clone())
                    };
                    let should_run = want && status.supported && status.installed && !status.busy;
                    if should_run && camera.is_none() {
                        match VirtualCamera::start() {
                            Ok(c) => {
                                eprintln!("[vcam] Snapera Camera is on");
                                camera = Some(c);
                                last_error.clear();
                            }
                            Err(e) => {
                                if e != last_error {
                                    eprintln!("[vcam] {e}");
                                }
                                last_error = e;
                            }
                        }
                    } else if !should_run && camera.is_some() {
                        camera = None;
                        eprintln!("[vcam] Snapera Camera is off");
                    }
                    {
                        let mut s = vcam.lock();
                        s.status.running = camera.is_some();
                        s.status.message = if !s.status.supported {
                            "Needs Windows 11".into()
                        } else if !s.status.installed {
                            "Not installed yet".into()
                        } else if !want {
                            "Turned off".into()
                        } else if camera.is_some() {
                            "Ready: choose \"Snapera Camera\" in any app".into()
                        } else if !last_error.is_empty() {
                            last_error.clone()
                        } else {
                            "Starting…".into()
                        };
                    }
                    std::thread::sleep(Duration::from_millis(500));
                }
            });
        if let Err(e) = spawned {
            eprintln!("[vcam] could not start the camera thread: {e}");
        }
    }

    /// Starts an elevated copy of Snapera to install or uninstall (UAC prompt).
    pub fn install(vcam: Vcam, install: bool) {
        {
            let mut s = vcam.lock();
            if s.status.busy {
                return;
            }
            s.status.busy = true;
            s.status.problem = None;
            s.status.message = "Waiting for Windows to approve…".into();
        }
        std::thread::spawn(move || {
            let result = std::env::current_exe()
                .map_err(|e| e.to_string())
                .and_then(|exe| {
                    let arg = if install {
                        "--install-camera"
                    } else {
                        "--uninstall-camera"
                    };
                    win::run_elevated(&exe, arg)
                });
            let (message, problem) = match result {
                Ok(0) => (if install { "Installed" } else { "Uninstalled" }.to_owned(), None),
                Ok(code) => {
                    let log = win::install_dir().join("install.log");
                    let detail = std::fs::read_to_string(&log).unwrap_or_default();
                    let why = format!("Couldn't {}: {}", if install { "install" } else { "uninstall" }, detail.trim().trim_start_matches("failed: "));
                    (format!("Failed (code {code})"), Some(why))
                }
                Err(e) => ("Not approved".to_owned(), Some(format!("Windows didn't approve it, or it couldn't start ({e})."))),
            };
            eprintln!("[vcam] {message} {}", problem.as_deref().unwrap_or(""));
            let mut s = vcam.lock();
            s.status.busy = false;
            s.status.message = message;
            s.status.problem = problem;
        });
    }

    pub fn open_log() {
        let log = win::log_path();
        let (program, arg) = if log.exists() {
            ("notepad", log)
        } else {
            ("explorer", win::install_dir())
        };
        if let Err(e) = std::process::Command::new(program).arg(&arg).spawn() {
            eprintln!("[vcam] could not open {}: {e}", arg.display());
        }
    }

    /// The elevated part: install or uninstall, log the result, return an exit code.
    pub fn install_here(install: bool) -> i32 {
        let dir = win::install_dir();
        let _ = std::fs::create_dir_all(&dir);
        let result = if install {
            std::env::current_exe()
                .map_err(|e| e.to_string())
                .and_then(|exe| {
                    let exe_dir = exe.parent().map(std::path::Path::to_path_buf).unwrap_or_default();
                    win::install_from(&exe_dir)
                })
                .map(|path| format!("installed {}", path.display()))
        } else {
            win::unregister()
                .map(|()| "uninstalled".to_owned())
                .map_err(|e| e.to_string())
        };
        let (line, code) = match result {
            Ok(m) => (m, 0),
            Err(e) => (format!("failed: {e}"), 1),
        };
        let _ = std::fs::write(dir.join("install.log"), format!("{line}\n"));
        code
    }
}

#[cfg(not(windows))]
mod platform {
    use super::Vcam;

    pub fn reader_alive() -> bool {
        false
    }

    pub fn write_frame(_w: u32, _h: u32, _bgra: &[u8]) {}

    pub fn spawn_control_thread(vcam: Vcam) {
        vcam.lock().status.message = "Snapera Camera is only available on Windows 11".into();
    }

    pub fn install(_vcam: Vcam, _install: bool) {}

    pub fn open_log() {}

    pub fn install_here(_install: bool) -> i32 {
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_big_output_is_fitted_to_the_camera() {
        assert_eq!(camera_size(1920, 1080), (1920, 1080));
        assert_eq!(camera_size(1280, 720), (1280, 720));
        assert_eq!(camera_size(2560, 1440), (1920, 1080));
        assert_eq!(camera_size(3840, 2160), (1920, 1080));
        // A tall one: as tall as the camera goes, and narrower.
        assert_eq!(camera_size(1440, 2560), (608, 1080));
        // A wide one keeps its shape too.
        assert_eq!(camera_size(3440, 1440), (1920, 804));
    }

    #[test]
    fn shrinking_keeps_the_picture() {
        // 4 by 4, left half blue, right half red, rows padded to 24 bytes.
        let (w, h, stride) = (4u32, 4u32, 24usize);
        let mut src = vec![0u8; stride * h as usize];
        for y in 0..h as usize {
            for x in 0..w as usize {
                let px = if x < 2 { [255, 0, 0, 255] } else { [0, 0, 255, 255] };
                src[y * stride + x * 4..y * stride + x * 4 + 4].copy_from_slice(&px);
            }
        }
        let out = shrunk(&src, w, h, stride, (2, 2));
        assert_eq!(out.len(), 2 * 2 * 4);
        assert_eq!(&out[0..4], &[255, 0, 0, 255]);
        assert_eq!(&out[4..8], &[0, 0, 255, 255]);
        assert_eq!(&out[8..12], &[255, 0, 0, 255]);
    }

    #[test]
    fn the_camera_is_off_while_only_the_output_shows() {
        assert!(camera_wanted(true, false));
        assert!(!camera_wanted(true, true));
        assert!(!camera_wanted(false, false));
        assert!(!camera_wanted(false, true));
    }

    #[test]
    fn systems_have_no_conflicts() {
        crate::system_check::assert_valid((follow_setting, link_frames));
    }
}
