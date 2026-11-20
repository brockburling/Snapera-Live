//! Webcam capture on a dedicated thread.
//!
//! The capture thread and the render thread share one slot that holds only the
//! newest frame, so there is no queue to back up, and pixel buffers are recycled
//! instead of reallocated.

use std::error::Error;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use bevy::prelude::Resource;
use nokhwa::Camera;

use crate::tracking::TrackerShared;
use nokhwa::pixel_format::RgbAFormat;
use nokhwa::utils::{
    ApiBackend, CameraFormat, CameraIndex, FrameFormat, RequestedFormat, RequestedFormatType,
};

/// Frame rate requested from the camera, and the app's approximate update rate.
pub const TARGET_FPS: u32 = 30;
pub const REQUEST_WIDTH: u32 = 1280;
pub const REQUEST_HEIGHT: u32 = 720;
const RETRY_DELAY: Duration = Duration::from_secs(2);

/// One decoded camera frame in RGBA8.
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Default)]
pub struct Slot {
    /// Newest decoded frame, waiting for the render thread to pick it up.
    pub latest: Option<Frame>,
    /// A spare pixel buffer handed back by the render thread for reuse.
    pub spare: Option<Vec<u8>>,
}

#[derive(Resource, Clone, Default)]
pub struct SharedSlot(Arc<Mutex<Slot>>);

impl SharedSlot {
    /// Locks the slot. A poisoned lock is still usable here: the data is just pixels.
    pub fn lock(&self) -> MutexGuard<'_, Slot> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Starts the capture thread. Each frame goes to the preview slot, and a
/// half-size copy goes to the face tracker.
pub fn spawn_capture_thread(slot: SharedSlot, tracker: TrackerShared) {
    let spawned = thread::Builder::new()
        .name("webcam-capture".into())
        .spawn(move || {
            list_cameras();
            loop {
                if let Err(err) = capture_loop(&slot, &tracker) {
                    eprintln!("[capture] {err}; retrying in {}s", RETRY_DELAY.as_secs());
                }
                thread::sleep(RETRY_DELAY);
            }
        });
    if let Err(err) = spawned {
        eprintln!("[capture] could not start the capture thread: {err}");
    }
}

fn list_cameras() {
    match nokhwa::query(ApiBackend::Auto) {
        Ok(cameras) if cameras.is_empty() => eprintln!("[capture] no cameras found"),
        Ok(cameras) => {
            for camera in cameras {
                eprintln!(
                    "[capture] found camera #{}: {}",
                    camera.index(),
                    camera.human_name()
                );
            }
        }
        Err(err) => eprintln!("[capture] could not list cameras: {err}"),
    }
}

/// Which camera to open. Set the SNAPERA_CAMERA environment variable to pick another one.
fn camera_index() -> CameraIndex {
    let index = std::env::var("SNAPERA_CAMERA")
        .ok()
        .and_then(|value| value.trim().parse::<u32>().ok())
        .unwrap_or(0);
    CameraIndex::Index(index)
}

/// Opens the camera, preferring 720p at the target frame rate and trying several
/// pixel formats, because cameras differ in what they offer.
fn open_camera() -> Result<Camera, Box<dyn Error>> {
    let wanted = [FrameFormat::MJPEG, FrameFormat::YUYV, FrameFormat::NV12];
    let mut last_error = None;

    for format in wanted {
        let target = CameraFormat::new_from(REQUEST_WIDTH, REQUEST_HEIGHT, format, TARGET_FPS);
        let requested = RequestedFormat::new::<RgbAFormat>(RequestedFormatType::Closest(target));
        match Camera::new(camera_index(), requested) {
            Ok(camera) => return Ok(camera),
            Err(err) => last_error = Some(err),
        }
    }

    // Last resort: let nokhwa pick any format it can decode.
    let requested =
        RequestedFormat::new::<RgbAFormat>(RequestedFormatType::AbsoluteHighestFrameRate);
    match Camera::new(camera_index(), requested) {
        Ok(camera) => Ok(camera),
        Err(err) => Err(last_error.unwrap_or(err).into()),
    }
}

fn capture_loop(slot: &SharedSlot, tracker: &TrackerShared) -> Result<(), Box<dyn Error>> {
    let mut camera = open_camera()?;
    camera.open_stream()?;

    let format = camera.camera_format();
    eprintln!(
        "[capture] opened \"{}\": {}x{} @ {} fps, {}",
        camera.info().human_name(),
        format.resolution().width(),
        format.resolution().height(),
        format.frame_rate(),
        format.format(),
    );

    let mut frames_this_period = 0u32;
    let mut period_start = Instant::now();

    loop {
        let buffer = camera.frame()?;
        let resolution = buffer.resolution();
        let (width, height) = (resolution.width(), resolution.height());
        let len = width as usize * height as usize * 4;

        // Reuse the buffer the render thread handed back, if it is the right size.
        let recycled = slot.lock().spare.take();
        let mut rgba = match recycled {
            Some(buf) if buf.len() == len => buf,
            _ => vec![0u8; len],
        };
        buffer.decode_image_to_buffer::<RgbAFormat>(&mut rgba)?;
        tracker.offer_frame(&rgba, width, height);

        {
            let mut guard = slot.lock();
            // If the render thread never picked up the previous frame, recycle its buffer.
            if let Some(stale) = guard.latest.replace(Frame {
                width,
                height,
                rgba,
            }) {
                guard.spare = Some(stale.rgba);
            }
        }

        frames_this_period += 1;
        if period_start.elapsed() >= Duration::from_secs(5) {
            let fps = frames_this_period as f32 / period_start.elapsed().as_secs_f32();
            eprintln!("[capture] {fps:.1} fps");
            frames_this_period = 0;
            period_start = Instant::now();
        }
    }
}
