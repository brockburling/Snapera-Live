//! Webcam capture on a dedicated thread.
//!
//! The capture thread and the render thread share one slot that holds only the
//! newest frame, so there is no queue to back up, and pixel buffers are recycled
//! instead of reallocated.
//!
//! The camera, resolution, frame rate and pixel format come from
//! [`CaptureControl`]. When they change, the thread closes the camera and opens
//! it again with the new settings.

use std::error::Error;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use bevy::prelude::Resource;
use nokhwa::Camera;
use nokhwa::pixel_format::RgbAFormat;
use nokhwa::utils::{
    ApiBackend, CameraFormat, CameraIndex, FrameFormat, RequestedFormat, RequestedFormatType,
};

use crate::settings::{CameraSettings, PixelFormat};
use crate::tracking::{TrackerShared, half_from_rgba};
use crate::webcam_picture::{self, Layout};

const RETRY_DELAY: Duration = Duration::from_secs(2);
/// With no camera connected, look for one this often.
const NO_CAMERA_RECHECK: Duration = Duration::from_secs(3);

/// One decoded camera frame in RGBA8.
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// Counts up with each camera frame. The tracker reports which frame its
    /// result came from, so the face cutouts are cut from that same frame.
    pub seq: u64,
}

#[derive(Default)]
pub struct Slot {
    /// The render thread shows the webcam's picture somewhere (the panel,
    /// the face cutouts, the output). Otherwise no whole pictures are made.
    pub wanted: bool,
    /// Newest decoded frame, waiting for the render thread to pick it up.
    pub latest: Option<Frame>,
    /// A spare pixel buffer handed back by the render thread for reuse.
    pub spare: Option<Vec<u8>>,
}

#[derive(Resource, Clone, Default)]
pub struct SharedSlot(Arc<Mutex<Slot>>);

/// Locks a mutex, ignoring poisoning: the data is plain values and pixels.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl SharedSlot {
    pub fn lock(&self) -> MutexGuard<'_, Slot> {
        lock(&self.0)
    }
}

/// What the camera should be opened with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaptureConfig {
    pub device: u32,
    pub device_name: String,
    pub off: bool,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub format: PixelFormat,
}

impl From<&CameraSettings> for CaptureConfig {
    fn from(c: &CameraSettings) -> Self {
        Self {
            device: c.device,
            device_name: c.device_name.clone(),
            off: c.off,
            width: c.width,
            height: c.height,
            fps: c.fps,
            format: c.format,
        }
    }
}

/// What the capture thread reports back.
#[derive(Clone, Debug, Default)]
pub struct CaptureStatus {
    pub cameras: Vec<String>,
    /// Position in `cameras` of the camera in use.
    pub selected: Option<usize>,
    /// Short description of the open stream, or of the last error.
    pub status: String,
    /// Frames per second actually arriving.
    pub fps: f32,
}

struct ControlInner {
    /// The wanted configuration and a counter that goes up when it changes.
    config: Mutex<(CaptureConfig, u64)>,
    status: Mutex<CaptureStatus>,
    refresh: AtomicBool,
}

/// Shared between the app and the capture thread.
#[derive(Resource, Clone)]
pub struct CaptureControl(Arc<ControlInner>);

impl CaptureControl {
    pub fn new(config: CaptureConfig) -> Self {
        Self(Arc::new(ControlInner {
            config: Mutex::new((config, 0)),
            status: Mutex::new(CaptureStatus {
                status: "Starting…".into(),
                ..CaptureStatus::default()
            }),
            refresh: AtomicBool::new(true),
        }))
    }

    /// Asks the thread to reopen the camera if the configuration changed.
    pub fn set_config(&self, config: CaptureConfig) {
        let mut guard = lock(&self.0.config);
        if guard.0 != config {
            guard.0 = config;
            guard.1 += 1;
        }
    }

    fn config(&self) -> (CaptureConfig, u64) {
        lock(&self.0.config).clone()
    }

    fn generation(&self) -> u64 {
        lock(&self.0.config).1
    }

    pub fn status(&self) -> CaptureStatus {
        lock(&self.0.status).clone()
    }

    fn update_status(&self, f: impl FnOnce(&mut CaptureStatus)) {
        f(&mut lock(&self.0.status));
    }

    /// Asks the thread to list the cameras again (it reopens the camera).
    pub fn request_refresh(&self) {
        self.0.refresh.store(true, Ordering::Relaxed);
        lock(&self.0.config).1 += 1;
    }
}

/// Starts the capture thread. A half-size copy of each frame goes to the face
/// tracker, and the whole of it to the slot when something shows it.
pub fn spawn_capture_thread(slot: SharedSlot, tracker: TrackerShared, control: CaptureControl) {
    let spawned = thread::Builder::new()
        .name("webcam-capture".into())
        .spawn(move || {
            let mut cameras: Vec<(CameraIndex, String)> = Vec::new();
            // Cameras that failed while picking one automatically; skipped next time.
            let mut failed: Vec<usize> = Vec::new();
            loop {
                if control.0.refresh.swap(false, Ordering::Relaxed) {
                    cameras = list_cameras();
                    failed.clear();
                    let names = cameras.iter().map(|(_, n)| n.clone()).collect();
                    control.update_status(|s| s.cameras = names);
                }
                let (config, generation) = control.config();
                if config.off {
                    control.update_status(|s| {
                        s.status = "Webcam off".into();
                        s.fps = 0.0;
                        s.selected = None;
                    });
                    wait_for_change(&control, generation, Duration::from_secs(3600));
                    continue;
                }
                if cameras.is_empty() {
                    control.update_status(|s| {
                        s.status =
                            "No webcam found. Plug one in: Snapera looks every few seconds."
                                .into();
                        s.fps = 0.0;
                        s.selected = None;
                    });
                    wait_for_change(&control, generation, NO_CAMERA_RECHECK);
                    // Look again, so a camera plugged in later is found.
                    control.0.refresh.store(true, Ordering::Relaxed);
                    continue;
                }
                let names: Vec<&str> = cameras.iter().map(|(_, n)| n.as_str()).collect();
                let auto = config.device_name.is_empty();
                if auto && failed.len() >= names.len() {
                    failed.clear();
                }
                let skip: &[usize] = if auto { &failed } else { &[] };
                let selected = choose_camera(&names, &config.device_name, config.device, skip);
                control.update_status(|s| s.selected = selected);
                let index = selected
                    .and_then(|i| cameras.get(i))
                    .map_or(CameraIndex::Index(config.device), |(i, _)| i.clone());
                if let Err(err) = capture_loop(&slot, &tracker, &control, config, index, generation)
                {
                    let message = explain(&err.to_string());
                    eprintln!(
                        "[capture] {message}; retrying in {}s",
                        RETRY_DELAY.as_secs()
                    );
                    control.update_status(|s| {
                        s.status = message;
                        s.fps = 0.0;
                    });
                    if auto && let Some(i) = selected {
                        failed.push(i);
                    }
                    wait_for_change(&control, generation, RETRY_DELAY);
                }
            }
        });
    if let Err(err) = spawned {
        eprintln!("[capture] could not start the capture thread: {err}");
    }
}

/// Sleeps for `max`, waking early if the settings change.
fn wait_for_change(control: &CaptureControl, generation: u64, max: Duration) {
    let until = Instant::now() + max;
    while Instant::now() < until && control.generation() == generation {
        thread::sleep(Duration::from_millis(100));
    }
}

fn list_cameras() -> Vec<(CameraIndex, String)> {
    match nokhwa::query(ApiBackend::Auto) {
        Ok(cameras) => {
            if cameras.is_empty() {
                eprintln!("[capture] no cameras found");
            }
            cameras
                .into_iter()
                .map(|camera| {
                    eprintln!(
                        "[capture] found camera #{}: {}",
                        camera.index(),
                        camera.human_name()
                    );
                    (camera.index().clone(), camera.human_name())
                })
                .collect()
        }
        Err(err) => {
            eprintln!("[capture] could not list cameras: {err}");
            Vec::new()
        }
    }
}

/// Cameras that only pass on another app's picture, not a real camera.
fn is_virtual(name: &str) -> bool {
    let n = name.to_lowercase();
    [
        "virtual",
        "snap camera",
        "obs",
        "broadcast",
        "xsplit",
        "nvidia",
        "droidcam",
    ]
    .iter()
    .any(|word| n.contains(word))
}

/// Turns common Windows camera errors into advice.
fn explain(error: &str) -> String {
    let e = error.to_lowercase();
    if e.contains("0xc00d3704") || e.contains("lack of hardware resources") || e.contains("in use")
    {
        "Your webcam is busy: another program is using it (Camera Hub, OBS, Discord…). \
         Close that program, or pick another webcam."
            .to_owned()
    } else if e.contains("0x80070005") || e.contains("access is denied") {
        "Windows blocks the webcam. In Windows' Settings, under Privacy, Camera, let desktop apps use it."
            .to_owned()
    } else {
        format!("The webcam didn't work: {error}")
    }
}

/// Picks the camera to open: the one with the saved name; with no saved name,
/// the first real (not virtual) camera that hasn't failed, then any camera
/// that hasn't failed; otherwise the saved position.
fn choose_camera(names: &[&str], wanted: &str, index: u32, failed: &[usize]) -> Option<usize> {
    if names.is_empty() {
        return None;
    }
    if !wanted.is_empty() {
        if let Some(i) = names.iter().position(|n| *n == wanted) {
            return Some(i);
        }
    } else {
        let ok = |i: &usize| !failed.contains(i);
        let real = (0..names.len()).filter(ok).find(|&i| !is_virtual(names[i]));
        if let Some(i) = real.or_else(|| (0..names.len()).find(ok)) {
            return Some(i);
        }
    }
    Some((index as usize).min(names.len() - 1))
}

fn frame_format(format: PixelFormat) -> Option<FrameFormat> {
    match format {
        PixelFormat::Auto => None,
        PixelFormat::Mjpeg => Some(FrameFormat::MJPEG),
        PixelFormat::Yuyv => Some(FrameFormat::YUYV),
        PixelFormat::Nv12 => Some(FrameFormat::NV12),
    }
}

/// Opens the camera as close as possible to the requested settings. With the
/// Auto format it tries several pixel formats, because cameras differ.
fn open_camera(config: &CaptureConfig, index: CameraIndex) -> Result<Camera, Box<dyn Error>> {
    let wanted: Vec<FrameFormat> = match frame_format(config.format) {
        Some(format) => vec![format],
        None => vec![FrameFormat::MJPEG, FrameFormat::YUYV, FrameFormat::NV12],
    };
    let mut last_error = None;

    for format in wanted {
        let target = CameraFormat::new_from(config.width, config.height, format, config.fps);
        let requested = RequestedFormat::new::<RgbAFormat>(RequestedFormatType::Closest(target));
        match Camera::new(index.clone(), requested) {
            Ok(camera) => return Ok(camera),
            Err(err) => last_error = Some(err),
        }
    }
    if config.format != PixelFormat::Auto {
        return Err(last_error
            .map_or_else(|| "camera did not open".to_owned(), |err| err.to_string())
            .into());
    }

    // Last resort: let nokhwa pick any format it can decode.
    let requested =
        RequestedFormat::new::<RgbAFormat>(RequestedFormatType::AbsoluteHighestFrameRate);
    match Camera::new(index, requested) {
        Ok(camera) => Ok(camera),
        Err(err) => Err(last_error.unwrap_or(err).into()),
    }
}

/// Speed rank of a pixel format: uncompressed formats need no decoding, so
/// they reach the tracker and the screen sooner and cost almost no CPU.
/// MJPEG must be decoded first, which takes several milliseconds per frame.
fn format_cost(format: FrameFormat) -> u8 {
    match format {
        FrameFormat::NV12 => 0,
        FrameFormat::YUYV => 1,
        FrameFormat::MJPEG => 2,
        _ => 3,
    }
}

/// With the Auto format: among the modes that give the requested size and
/// frame rate, the cheapest pixel format. Cameras on USB 3 usually offer
/// uncompressed video at full size; USB 2 cameras only offer it at small
/// sizes, so they keep MJPEG at HD. Returns None to keep the current mode.
fn cheapest_format(
    formats: &[CameraFormat],
    current: CameraFormat,
    width: u32,
    height: u32,
    fps: u32,
) -> Option<CameraFormat> {
    let size = (current.resolution().width(), current.resolution().height());
    // Keep the size the camera was opened at when it isn't the one asked for
    // (the closest available), so only the pixel format changes.
    let want = if size == (width, height) {
        (width, height)
    } else {
        size
    };
    // nokhwa's Windows backend reports the opened mode's rate wrongly (as 1),
    // so look its real rate up in the list of modes.
    let current_fps = if current.frame_rate() > 1 {
        current.frame_rate()
    } else {
        formats
            .iter()
            .filter(|f| {
                f.format() == current.format()
                    && (f.resolution().width(), f.resolution().height()) == size
            })
            .map(CameraFormat::frame_rate)
            .max()
            .unwrap_or(fps)
    };
    let min_fps = fps.min(current_fps).max(1);
    formats
        .iter()
        .filter(|f| {
            (f.resolution().width(), f.resolution().height()) == want
                && f.frame_rate() >= min_fps
                && format_cost(f.format()) < 3
        })
        .min_by_key(|f| (format_cost(f.format()), f.frame_rate().abs_diff(fps)))
        .copied()
        .filter(|f| format_cost(f.format()) < format_cost(current.format()))
}

/// Switches an opened camera to an uncompressed format when it offers one at
/// the same size and rate (see [`cheapest_format`]).
fn prefer_uncompressed(camera: &mut Camera, config: &CaptureConfig) {
    let current = camera.camera_format();
    let Ok(formats) = camera.compatible_camera_formats() else {
        return;
    };
    let Some(better) = cheapest_format(&formats, current, config.width, config.height, config.fps)
    else {
        return;
    };
    let request = RequestedFormat::new::<RgbAFormat>(RequestedFormatType::Exact(better));
    match camera.set_camera_requset(request) {
        Ok(_) => eprintln!("[capture] using {} to skip MJPEG decoding", better.format()),
        Err(err) => eprintln!("[capture] could not switch to {}: {err}", better.format()),
    }
}

/// This many damaged pictures in a row (about a second of them), and the
/// camera is started again.
const MOST_DAMAGED: u32 = 30;

/// Streams frames until the configuration changes (returns Ok) or the camera
/// fails (returns the error).
fn capture_loop(
    slot: &SharedSlot,
    tracker: &TrackerShared,
    control: &CaptureControl,
    config: CaptureConfig,
    index: CameraIndex,
    generation: u64,
) -> Result<(), Box<dyn Error>> {
    let mut camera = open_camera(&config, index)?;
    if config.format == PixelFormat::Auto {
        prefer_uncompressed(&mut camera, &config);
    }
    camera.open_stream()?;

    // The frame rate is measured below: nokhwa's Windows backend reports the
    // denominator of the frame-rate fraction (always 1) instead of the rate.
    let format = camera.camera_format();
    let description = format!(
        "{}×{} · {}{}",
        format.resolution().width(),
        format.resolution().height(),
        format.format(),
        if format.format() == FrameFormat::MJPEG {
            " (decoded on the CPU)"
        } else {
            " (no decoding needed)"
        },
    );
    eprintln!(
        "[capture] opened \"{}\": {description}",
        camera.info().human_name()
    );
    control.update_status(|s| s.status = description);

    let mut frames_this_period = 0u32;
    let mut seq = 0u64;
    // Pictures in a row that came damaged.
    let mut damaged = 0u32;
    // A buffer to work in, while the render thread takes none.
    let mut kept: Option<Vec<u8>> = None;
    let mut period_start = Instant::now();

    loop {
        if control.generation() != generation {
            eprintln!("[capture] settings changed; reopening the camera");
            return Ok(());
        }
        let buffer = camera.frame()?;
        let resolution = buffer.resolution();
        let (width, height) = (resolution.width(), resolution.height());
        seq += 1;
        let (w, h) = (width as usize, height as usize);
        let data = buffer.buffer();
        let layout = Layout::of(buffer.source_frame_format(), data.len(), w, h);
        let track = tracker.wants_frame();
        let show = slot.lock().wanted;
        // (Squeezed: opened once, whole if it's shown and else at half size.)
        let half_only = layout.is_none() && !show && buffer.source_frame_format() == FrameFormat::MJPEG;
        let mut good = true;
        // The tracker's half-size picture comes straight from the camera's:
        // nothing else needs making while only the avatar shows.
        if track && let Some(layout) = layout {
            tracker.offer_frame(width, height, seq, |rgb| {
                webcam_picture::to_half_rgb(layout, data, w, h, rgb);
                true
            });
        } else if track && half_only {
            good = tracker.offer_frame(width, height, seq, |rgb| webcam_picture::half_from_mjpeg(data, w, h, rgb));
        }
        // The whole picture, if something shows it (or it's in a form only
        // the camera library knows).
        if show || (track && layout.is_none() && !half_only) {
            let len = w * h * 4;
            // In the buffer the render thread handed back, if it's the right size.
            let mut rgba = match slot.lock().spare.take().or_else(|| kept.take()) {
                Some(buf) if buf.len() == len => buf,
                _ => vec![0u8; len],
            };
            match layout {
                Some(layout) => webcam_picture::to_rgba(layout, data, w, h, &mut rgba),
                None => good = buffer.decode_image_to_buffer::<RgbAFormat>(&mut rgba).is_ok(),
            }
            if track && layout.is_none() && good {
                tracker.offer_frame(width, height, seq, |rgb| {
                    half_from_rgba(&rgba, w, rgb);
                    true
                });
            }
            if show && good {
                let mut guard = slot.lock();
                // If the render thread never picked up the previous frame, recycle its buffer.
                if let Some(stale) = guard.latest.replace(Frame { width, height, rgba, seq }) {
                    guard.spare = Some(stale.rgba);
                }
            } else {
                kept = Some(rgba);
            }
        }
        // A damaged picture now and then is passed over (a loose plug, a busy
        // USB port); nothing but damaged ones is the camera's problem.
        damaged = if good { 0 } else { damaged + 1 };
        if damaged >= MOST_DAMAGED {
            return Err("the webcam's pictures arrive damaged".into());
        }

        frames_this_period += 1;
        let elapsed = period_start.elapsed();
        if elapsed >= Duration::from_secs(1) {
            let fps = frames_this_period as f32 / elapsed.as_secs_f32();
            control.update_status(|s| s.fps = fps);
            frames_this_period = 0;
            period_start = Instant::now();
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn auto_prefers_uncompressed_at_the_same_size_and_rate() {
        use super::*;
        let f = |w, h, fmt, fps| CameraFormat::new_from(w, h, fmt, fps);
        let mjpeg = f(1920, 1080, FrameFormat::MJPEG, 30);
        let modes = [
            mjpeg,
            f(1920, 1080, FrameFormat::NV12, 60),
            f(1920, 1080, FrameFormat::YUYV, 30),
            f(640, 480, FrameFormat::YUYV, 30),
        ];
        // A USB 3 camera: NV12 at full size.
        assert_eq!(
            cheapest_format(&modes, mjpeg, 1920, 1080, 30).map(|m| m.format()),
            Some(FrameFormat::NV12)
        );
        // A USB 2 camera: uncompressed only at a smaller size, so keep MJPEG.
        let usb2 = [mjpeg, f(1920, 1080, FrameFormat::YUYV, 5)];
        assert_eq!(cheapest_format(&usb2, mjpeg, 1920, 1080, 30), None);
        // Windows reports the opened mode's rate as 1; still no slow switch.
        let reported = f(1920, 1080, FrameFormat::MJPEG, 1);
        assert_eq!(cheapest_format(&usb2, reported, 1920, 1080, 30), None);
    }

    use super::*;

    const CAMS: [&str; 3] = ["Elgato Virtual Camera", "Elgato Facecam", "Snap Camera"];

    #[test]
    fn skips_virtual_cameras_by_default() {
        assert_eq!(choose_camera(&CAMS, "", 0, &[]), Some(1));
    }

    #[test]
    fn moves_on_when_the_automatic_pick_is_busy() {
        // The Facecam is busy, so try the first camera that hasn't failed.
        assert_eq!(choose_camera(&CAMS, "", 0, &[1]), Some(0));
        assert_eq!(choose_camera(&CAMS, "", 0, &[0, 1]), Some(2));
    }

    #[test]
    fn explains_a_busy_camera() {
        let text = explain(
            "Could not capture frame: Hardware MFT failed to start streaming due to \
             lack of hardware resources. (0xC00D3704)",
        );
        assert!(text.starts_with("Your webcam is busy"), "{text}");
    }

    #[test]
    fn finds_the_saved_camera_by_name() {
        assert_eq!(choose_camera(&CAMS, "Snap Camera", 0, &[]), Some(2));
    }

    #[test]
    fn falls_back_to_the_saved_position() {
        assert_eq!(choose_camera(&CAMS, "Unplugged Cam", 1, &[]), Some(1));
        assert_eq!(choose_camera(&CAMS, "Unplugged Cam", 9, &[]), Some(2));
        assert_eq!(choose_camera(&[], "", 0, &[]), None);
    }
}
